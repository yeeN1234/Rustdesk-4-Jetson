// SPDX-License-Identifier: MS-PL
// One-time setup before PcInitializeAdapterDriver. Each bridge pin needs
// independent storage and its own MediaCategories entry in RdVirtual.inf.
struct RdEndpoint {
    ENDPOINT_MINIPAIR pair;
    PCFILTER_DESCRIPTOR topology;
    PCPIN_DESCRIPTOR pins[2];
};

// WaveRT reports periods in units of 100 ns. Default mode uses groups
// of 240 frames, allowing a 5 ms event for applications that request it.
// Shared-mode clients can still use the system's normal 10 ms period.
static KSAUDIO_PACKETSIZE_CONSTRAINTS2 PacketSizes = {
    2 * HNSTIME_PER_MILLISECOND, FILE_LONG_ALIGNMENT, 0, 1,
    { { STATIC_AUDIO_SIGNALPROCESSINGMODE_DEFAULT, 240, 0 } }
};
static const SIMPLEAUDIOSAMPLE_DEVPROPERTY WaveProperties[] = {
    { &DEVPKEY_KsAudio_PacketSize_Constraints2, DEVPROP_TYPE_BINARY,
        sizeof(PacketSizes), &PacketSizes }
};

static RdEndpoint MicFeed;
static const GUID NameMicFeed = { 0x482bc2ed, 0xa026, 0x4bd9, { 0x81, 0x6b, 0x8e, 0x89, 0x61, 0x9a, 0xc7, 0xca } };
static WCHAR WaveMicFeed[] = L"WaveMicFeed";
static WCHAR TopologyMicFeed[] = L"TopologyMicFeed";

static RdEndpoint Microphone;
static const GUID NameMicrophone = { 0x84ae3a5a, 0x9647, 0x42c5, { 0x9d, 0xf3, 0xd4, 0xc6, 0x2e, 0x19, 0x6f, 0xee } };
static WCHAR WaveMicrophone[] = L"WaveMicrophone";
static WCHAR TopologyMicrophone[] = L"TopologyMicrophone";

static RdEndpoint MixFeed;
static const GUID NameMixFeed = { 0x2c95655e, 0x43f8, 0x4ce7, { 0xb1, 0xa7, 0x60, 0xf9, 0x62, 0xc8, 0xff, 0x39 } };
static WCHAR WaveMixFeed[] = L"WaveMixFeed";
static WCHAR TopologyMixFeed[] = L"TopologyMixFeed";

static RdEndpoint MixInput;
static const GUID NameMixInput = { 0xb4b6426e, 0x67b1, 0x4333, { 0x83, 0xaf, 0x20, 0x88, 0x44, 0x6c, 0xee, 0x8c } };
static WCHAR WaveMixInput[] = L"WaveMixInput";
static WCHAR TopologyMixInput[] = L"TopologyMixInput";

static void ConfigureEndpoint(RdEndpoint& ep, ENDPOINT_MINIPAIR& base,
    ULONG which, bool capture, const GUID& name, PWSTR wave, PWSTR topology)
{
    RtlCopyMemory(&ep.pair, &base, sizeof(ep.pair));
    RtlCopyMemory(&ep.topology, base.TopoDescriptor, sizeof(ep.topology));
    RtlCopyMemory(ep.pins, base.TopoDescriptor->Pins, sizeof(ep.pins));
    ep.pins[capture ? KSPIN_TOPO_MIC_ELEMENTS : KSPIN_TOPO_LINEOUT_DEST].KsPinDescriptor.Name = &name;
    ep.topology.Pins = ep.pins;
    ep.pair.TopoDescriptor = &ep.topology;
    ep.pair.TopoName = topology;
    ep.pair.WaveName = wave;
    ep.pair.WaveInterfaceProperties = WaveProperties;
    ep.pair.WaveInterfacePropertyCount = SIZEOF_ARRAY(WaveProperties);
    ep.pair.RouteIndex = which;
}

static void ConfigureEndpoints()
{
    static_assert(SIZEOF_ARRAY(SpeakerTopoMiniportPins) == 2);
    static_assert(SIZEOF_ARRAY(MicArray1TopoMiniportPins) == 2);
    ConfigureEndpoint(MicFeed, SpeakerMiniports, 0, false,
        NameMicFeed, WaveMicFeed, TopologyMicFeed);
    ConfigureEndpoint(Microphone, MicArray1Miniports, 0, true,
        NameMicrophone, WaveMicrophone, TopologyMicrophone);
    ConfigureEndpoint(MixFeed, SpeakerMiniports, 1, false,
        NameMixFeed, WaveMixFeed, TopologyMixFeed);
    ConfigureEndpoint(MixInput, MicArray1Miniports, 1, true,
        NameMixInput, WaveMixInput, TopologyMixInput);
}
