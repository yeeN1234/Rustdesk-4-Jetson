// Windows shared-mode fast path. No endpoint defaults, volume, or effects are
// changed. The client and its services live and die on one MTA worker thread.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <audioclient.h>
#include <mmdeviceapi.h>
#include <audiopolicy.h>
#include <ks.h>
#include <ksmedia.h>
#include <wrl.h>
#include <algorithm>
#include <cstdint>
#include <cwchar>
#include <memory>
#include <new>
#include <type_traits>

#if __has_include(<audioclientactivationparams.h>)
#include <audioclientactivationparams.h>
#endif

namespace {
using Microsoft::WRL::ComPtr;
constexpr UINT32 kRate = 48000;
constexpr UINT32 kPeriod = kRate / 200;

struct Handle {
    HANDLE value = nullptr;
    ~Handle() { if (value) CloseHandle(value); }
    bool event() {
        value = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        return value != nullptr;
    }
};

struct Stream {
    Handle wake;
    Handle process;
    ComPtr<IAudioClient> client;
    ComPtr<IAudioCaptureClient> input;
    ComPtr<IAudioRenderClient> output;
    UINT32 channels = 0;
    UINT32 size = 0;
    bool started = false;
    ~Stream() { if (started) client->Stop(); }

    HRESULT start(bool render) {
        if (!wake.event()) return E_OUTOFMEMORY;
        HRESULT hr = client->GetBufferSize(&size);
        if (FAILED(hr) || !size || size > 8192) return E_FAIL;
        hr = client->SetEventHandle(wake.value);
        if (FAILED(hr)) return hr;
        if (render) {
            hr = client->GetService(IID_PPV_ARGS(&output));
        } else {
            hr = client->GetService(IID_PPV_ARGS(&input));
        }
        if (FAILED(hr)) return hr;
        hr = client->Start();
        started = SUCCEEDED(hr);
        return hr;
    }
};

bool supported(const WAVEFORMATEX& f) {
    if (f.nSamplesPerSec != kRate || f.wBitsPerSample != 32 ||
        (f.nChannels != 1 && f.nChannels != 2) ||
        f.nBlockAlign != f.nChannels * sizeof(float)) return false;
    if (f.wFormatTag == WAVE_FORMAT_IEEE_FLOAT) return true;
    if (f.wFormatTag != WAVE_FORMAT_EXTENSIBLE ||
        f.cbSize < sizeof(WAVEFORMATEXTENSIBLE) - sizeof(f)) return false;
    return reinterpret_cast<const WAVEFORMATEXTENSIBLE*>(&f)->SubFormat ==
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
}

HRESULT fast_device(Stream& s, LPCWSTR id, bool render) {
    ComPtr<IMMDeviceEnumerator> enumerator;
    HRESULT hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr,
        CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&enumerator));
    if (FAILED(hr)) return hr;
    ComPtr<IMMDevice> dev;
    hr = enumerator->GetDevice(id, &dev);
    if (FAILED(hr)) return hr;
    ComPtr<IMMEndpoint> ep;
    EDataFlow flow;
    if (FAILED(dev.As(&ep)) || FAILED(ep->GetDataFlow(&flow)) ||
        flow != (render ? eRender : eCapture)) return E_INVALIDARG;
    ComPtr<IAudioClient3> client;
    hr = dev->Activate(__uuidof(IAudioClient3), CLSCTX_INPROC_SERVER,
        nullptr, reinterpret_cast<void**>(client.GetAddressOf()));
    if (FAILED(hr)) return hr;
    WAVEFORMATEX* raw = nullptr;
    hr = client->GetMixFormat(&raw);
    if (FAILED(hr)) return hr;
    std::unique_ptr<WAVEFORMATEX, decltype(&CoTaskMemFree)> fmt(raw, CoTaskMemFree);
    if (!raw || !supported(*raw)) return AUDCLNT_E_UNSUPPORTED_FORMAT;
    UINT32 normal = 0, unit = 0, min = 0, max = 0;
    hr = client->GetSharedModeEnginePeriod(raw, &normal, &unit, &min, &max);
    if (FAILED(hr) || !unit || min > kPeriod || max < kPeriod || kPeriod % unit)
        return S_FALSE;
    // Only use the fast path if an exact 5 ms period is available. Otherwise
    // the ordinary CPAL route handles 44.1 kHz, other formats and busy engines.
    hr = client->InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, kPeriod, raw, nullptr);
    if (FAILED(hr)) return hr;
    s.channels = raw->nChannels;
    s.client = client;
    return s.start(render);
}

// A process loopback stream has no device-wide fallback. Only the explicitly
// chosen process tree is included. Keep a handle for the lifetime of the tap
// and check its creation time to reject a recycled PID.
bool open_source(DWORD pid, Handle& handle, ULONGLONG& birth, wchar_t* name, DWORD cap) {
    if (pid <= 4 || pid == GetCurrentProcessId()) return false;
    DWORD session = 0, current = 0;
    if (!ProcessIdToSessionId(pid, &session) ||
        !ProcessIdToSessionId(GetCurrentProcessId(), &current) || session != current)
        return false;
    handle.value = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,
        FALSE, pid);
    if (!handle.value || WaitForSingleObject(handle.value, 0) != WAIT_TIMEOUT)
        return false;
    FILETIME created, exit, kernel, user;
    if (!GetProcessTimes(handle.value, &created, &exit, &kernel, &user)) return false;
    birth = (static_cast<ULONGLONG>(created.dwHighDateTime) << 32) | created.dwLowDateTime;
    WCHAR path[1024];
    DWORD size = ARRAYSIZE(path);
    if (!QueryFullProcessImageNameW(handle.value, 0, path, &size)) return false;
    const wchar_t* base = wcsrchr(path, L'\\');
    base = base ? base + 1 : path;
    if (!*base || _wcsicmp(base, L"rustdesk.exe") == 0 ||
        _wcsicmp(base, L"audiodg.exe") == 0 ||
        _wcsicmp(base, L"svchost.exe") == 0) return false;
    return wcscpy_s(name, cap, base) == 0;
}

#ifdef VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK
class Completion final : public Microsoft::WRL::RuntimeClass<
    Microsoft::WRL::RuntimeClassFlags<Microsoft::WRL::ClassicCom>,
    IActivateAudioInterfaceCompletionHandler, Microsoft::WRL::FtmBase> {
public:
    Handle ready;
    STDMETHOD(ActivateCompleted)(IActivateAudioInterfaceAsyncOperation*) override {
        SetEvent(ready.value);
        return S_OK;
    }
};

HRESULT app_device(Stream& s, DWORD pid, ULONGLONG expected) {
    ULONGLONG birth = 0;
    WCHAR name[260];
    if (!open_source(pid, s.process, birth, name, ARRAYSIZE(name)) || birth != expected)
        return E_ACCESSDENIED;
    // Importing this newer API at load time would prevent even non-audio
    // sessions from starting on downlevel Windows. Use the system DLL only.
    std::unique_ptr<std::remove_pointer_t<HMODULE>, decltype(&FreeLibrary)> mmdev(
        LoadLibraryExW(L"mmdevapi.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32), FreeLibrary);
    if (!mmdev) return E_NOTIMPL;
    auto activate = reinterpret_cast<decltype(&ActivateAudioInterfaceAsync)>(
        GetProcAddress(mmdev.get(), "ActivateAudioInterfaceAsync"));
    if (!activate) return E_NOTIMPL;
    auto completion = Microsoft::WRL::Make<Completion>();
    if (!completion || !completion->ready.event()) return E_OUTOFMEMORY;
    AUDIOCLIENT_ACTIVATION_PARAMS params{};
    params.ActivationType = AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK;
    params.ProcessLoopbackParams.TargetProcessId = pid;
    params.ProcessLoopbackParams.ProcessLoopbackMode = PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE;
    PROPVARIANT activation{};
    activation.vt = VT_BLOB;
    activation.blob.cbSize = sizeof(params);
    activation.blob.pBlobData = reinterpret_cast<BYTE*>(&params);
    ComPtr<IActivateAudioInterfaceAsyncOperation> op;
    HRESULT hr = activate(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        __uuidof(IAudioClient), &activation, completion.Get(), &op);
    if (FAILED(hr)) return hr;
    if (WaitForSingleObject(completion->ready.value, 2000) != WAIT_OBJECT_0)
        return HRESULT_FROM_WIN32(ERROR_TIMEOUT);
    HRESULT result = E_FAIL;
    ComPtr<IUnknown> activated;
    hr = op->GetActivateResult(&result, &activated);
    if (FAILED(hr) || FAILED(result) || !activated ||
        WaitForSingleObject(s.process.value, 0) != WAIT_TIMEOUT) return E_FAIL;
    hr = activated.As(&s.client);
    if (FAILED(hr)) return hr;
    WAVEFORMATEX fmt{WAVE_FORMAT_IEEE_FLOAT, 2, kRate, kRate * 8, 8, 32, 0};
    // The virtual process endpoint rejects NOPERSIST, unlike a hardware
    // endpoint. Request only the loopback capture flags it supports.
    hr = s.client->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK |
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        0, 0, &fmt, nullptr);
    if (FAILED(hr)) return hr;
    s.channels = 2;
    return s.start(false);
}
#endif
} // namespace

extern "C" int rd_mic_app_name(DWORD pid, ULONGLONG* birth, WCHAR* name, DWORD cap) {
#ifdef VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK
    Handle process;
    return open_source(pid, process, *birth, name, cap);
#else
    return 0;
#endif
}

extern "C" HRESULT rd_mic_open(LPCWSTR id, int render, DWORD pid, ULONGLONG birth,
    void** result, UINT32* channels) {
    std::unique_ptr<Stream> s(new (std::nothrow) Stream);
    if (!s) return E_OUTOFMEMORY;
    HRESULT hr = E_INVALIDARG;
    if (id && !pid) hr = fast_device(*s, id, render != 0);
#ifdef VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK
    else if (!id && pid && !render) hr = app_device(*s, pid, birth);
#endif
    if (hr != S_OK) return hr;
    *channels = s->channels;
    *result = s.release();
    return S_OK;
}

extern "C" void rd_mic_close(void* stream) {
    delete static_cast<Stream*>(stream);
}

// Returns frame count, zero on timeout and a negative value on invalidation.
// A successful read has copied the input already. A successful render wait
// must be followed by one rd_mic_write with the corresponding frame count.
extern "C" int rd_mic_wait(void* stream, float* data, UINT32 maxFloats) {
    auto& s = *static_cast<Stream*>(stream);
    if (s.process.value && WaitForSingleObject(s.process.value, 0) != WAIT_TIMEOUT)
        return -1;
    UINT32 n = 0;
    if (s.input && FAILED(s.input->GetNextPacketSize(&n))) return -1;
    if (!n) {
        DWORD wait = WaitForSingleObject(s.wake.value, 20);
        if (wait == WAIT_TIMEOUT) return 0;
        if (wait != WAIT_OBJECT_0) return -1;
    }
    if (s.output) {
        if (FAILED(s.client->GetCurrentPadding(&n)) || n > s.size) return -1;
        return static_cast<int>(std::min(s.size - n, maxFloats / s.channels));
    }
    BYTE* src = nullptr;
    DWORD flags = 0;
    auto hr = s.input->GetBuffer(&src, &n, &flags, nullptr, nullptr);
    if (hr == AUDCLNT_S_BUFFER_EMPTY) return 0;
    if (FAILED(hr)) return -1;
    const bool valid = n <= maxFloats / s.channels;
    if (valid) {
        auto bytes = n * s.channels * sizeof(float);
        if ((flags & AUDCLNT_BUFFERFLAGS_SILENT) || !src) memset(data, 0, bytes);
        else memcpy(data, src, bytes);
    }
    if (FAILED(s.input->ReleaseBuffer(n)) || !valid) return -1;
    return static_cast<int>(n);
}

extern "C" HRESULT rd_mic_write(void* stream, const float* samples, UINT32 frames) {
    auto& s = *static_cast<Stream*>(stream);
    if (!s.output || frames > s.size) return E_INVALIDARG;
    BYTE* dest = nullptr;
    HRESULT hr = s.output->GetBuffer(frames, &dest);
    if (FAILED(hr)) return hr;
    memcpy(dest, samples, frames * s.channels * sizeof(float));
    return s.output->ReleaseBuffer(frames, 0);
}
