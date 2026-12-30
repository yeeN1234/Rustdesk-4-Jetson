// Windows only. Two test processes render independent, sub-16-bit calibration
// signals. Only the chosen process tree is captured. No input device, audio
// files, session enumeration, volume changes or device changes are involved.
#include "../../src/microphone/wasapi.cc"
#include <functiondiscoverykeys_devpkey.h>
#include <cmath>
#include <cstdio>
#include <string>
#include <vector>

#ifndef VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK
#error This check needs a Windows SDK with process loopback support
#endif

namespace {
constexpr double tau = 6.283185307179586;
constexpr double level = 1.e-6; // -120 dBFS peak
constexpr unsigned first = 950, second = 1650;

HRESULT render(unsigned hz, HANDLE stop) {
    ComPtr<IMMDeviceEnumerator> en;
    ComPtr<IMMDevice> dev;
    ComPtr<IPropertyStore> store;
    ComPtr<IAudioClient> c;
    ComPtr<IAudioRenderClient> r;
#define TRY(x) do { HRESULT hr_ = (x); if (FAILED(hr_)) return hr_; } while (0)
    TRY(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_INPROC_SERVER,
        IID_PPV_ARGS(&en)));
    TRY(en->GetDefaultAudioEndpoint(eRender, eConsole, &dev));
    TRY(dev->OpenPropertyStore(STGM_READ, &store));
    PROPVARIANT value{};
    TRY(store->GetValue(PKEY_Device_FriendlyName, &value));
    bool ok = value.vt == VT_LPWSTR && !wcsstr(value.pwszVal, L"CABLE") &&
        !wcsstr(value.pwszVal, L"RustDesk");
    PropVariantClear(&value);
    if (!ok) return E_ACCESSDENIED;
    TRY(dev->Activate(__uuidof(IAudioClient), CLSCTX_INPROC_SERVER,
        nullptr, reinterpret_cast<void**>(c.GetAddressOf())));
    WAVEFORMATEX fmt{WAVE_FORMAT_IEEE_FLOAT, 2, kRate, kRate * 8, 8, 32, 0};
    TRY(c->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK |
        AUDCLNT_STREAMFLAGS_NOPERSIST | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 500000, 0, &fmt, nullptr));
    Handle event;
    if (!event.event()) return E_FAIL;
    TRY(c->SetEventHandle(event.value));
    UINT32 size = 0;
    TRY(c->GetBufferSize(&size));
    TRY(c->GetService(IID_PPV_ARGS(&r)));
    TRY(c->Start());
    const auto start = GetTickCount64();
    unsigned tick = 0;
    while (GetTickCount64() - start < 12000 && WaitForSingleObject(stop, 0) == WAIT_TIMEOUT) {
        if (WaitForSingleObject(event.value, 100) != WAIT_OBJECT_0) continue;
        UINT32 used = 0;
        TRY(c->GetCurrentPadding(&used));
        if (used >= size) continue;
        BYTE* data = nullptr;
        TRY(r->GetBuffer(size - used, &data));
        auto out = reinterpret_cast<float*>(data);
        for (UINT32 i = used; i < size; i++) {
            const auto sample = static_cast<float>(level * std::sin(tau * hz * tick++ / kRate));
            *out++ = sample;
            *out++ = sample;
        }
        TRY(r->ReleaseBuffer(size - used, 0));
    }
    return c->Stop();
#undef TRY
}

struct Child {
    Handle process;
    Handle stop;
    DWORD pid = 0;
    ULONGLONG birth = 0;
    bool start(unsigned hz) {
        WCHAR path[4096];
        if (!GetModuleFileNameW(nullptr, path, ARRAYSIZE(path)) || !stop.event()) return false;
        if (!SetHandleInformation(stop.value, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT))
            return false;
        std::wstring args = L"\"" + std::wstring(path) + L"\" " + std::to_wstring(hz) +
            L" " + std::to_wstring(reinterpret_cast<uintptr_t>(stop.value));
        STARTUPINFOW info{};
        info.cb = sizeof(info);
        PROCESS_INFORMATION pi{};
        BOOL created = CreateProcessW(path, args.data(), nullptr, nullptr, TRUE, CREATE_NO_WINDOW,
            nullptr, nullptr, &info, &pi);
        SetHandleInformation(stop.value, HANDLE_FLAG_INHERIT, 0);
        if (!created) return false;
        CloseHandle(pi.hThread);
        process.value = pi.hProcess;
        pid = pi.dwProcessId;
        WCHAR name[260];
        return rd_mic_app_name(pid, &birth, name, ARRAYSIZE(name)) != 0;
    }
    void end() {
        if (!process.value) return;
        SetEvent(stop.value);
        WaitForSingleObject(process.value, 2000);
    }
    ~Child() { end(); }
};

// Evaluate short independent windows, so scheduler stalls do not cancel phase.
double strength(const std::vector<float>& audio, unsigned hz) {
    constexpr size_t window = 2400;
    double total = 0;
    for (size_t p = 0; p + window <= audio.size(); p += window) {
        double x = 0, y = 0;
        for (size_t i = 0; i < window; i++) {
            x += audio[p+i] * std::cos(tau * hz * i / kRate);
            y += audio[p+i] * std::sin(tau * hz * i / kRate);
        }
        total += std::hypot(x, y);
    }
    return 2. * total / (window * (audio.size() / window)) / level;
}

int check() {
    Child a, b;
    if (!a.start(first) || !b.start(second)) return 10;
    UINT32 channels = 0;
    void* raw = nullptr;
    if (rd_mic_open(nullptr, 0, GetCurrentProcessId(), 0, &raw, &channels) != E_ACCESSDENIED ||
        rd_mic_open(nullptr, 0, a.pid, a.birth ^ 1, &raw, &channels) != E_ACCESSDENIED) return 11;
    struct Tap { void* ptr = nullptr; ~Tap(){ if (ptr) rd_mic_close(ptr); } } taps[2];
    Child* children[] = {&a, &b};
    for (int i = 0; i < 2; ++i) {
        auto& child = *children[i];
        HRESULT hr = rd_mic_open(nullptr, 0, child.pid, child.birth, &taps[i].ptr, &channels);
        if (hr != S_OK || channels != 2) {
            printf("tap open failed %08lx\n", hr);
            return 12;
        }
    }
    std::vector<float> samples[2];
    float buffer[16384];
    const auto start = GetTickCount64();
    while (GetTickCount64() - start < 4000 && (samples[0].size() < kRate || samples[1].size() < kRate)) {
        for (int i = 0; i < 2; ++i) {
            int n = rd_mic_wait(taps[i].ptr, buffer, ARRAYSIZE(buffer));
            if (n < 0) return 13;
            for (int j = 0; j < n; ++j) samples[i].push_back(buffer[j * channels]);
        }
    }
    for (int i = 0; i < 2; ++i) {
        if (samples[i].size() < kRate / 2) return 14;
        double wanted = strength(samples[i], i ? second : first);
        double other = strength(samples[i], i ? first : second);
        printf("tap %d frames=%zu selected=%.5f other=%.5f\n",
            i+1, samples[i].size(), wanted, other);
        if (!(wanted > .001 && other < wanted * .05)) return 15;
    }
    a.end();
    if (rd_mic_wait(taps[0].ptr, buffer, ARRAYSIZE(buffer)) != -1) return 16;
    puts("PASS separate process trees, stale selection, self exclusion, exit detection");
    return 0;
}
}

int wmain(int argc, wchar_t* argv[]) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) return 1;
    int code = 0;
    if (argc == 3) {
        unsigned hz = wcstoul(argv[1], nullptr, 10);
        if (hz != first && hz != second) return 2;
        code = FAILED(render(hz, reinterpret_cast<HANDLE>(_wcstoui64(argv[2], nullptr, 10)))) ? 3 : 0;
    } else {
        code = check();
    }
    CoUninitialize();
    return code;
}
