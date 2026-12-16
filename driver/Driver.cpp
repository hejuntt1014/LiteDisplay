/*++

Copyright (c) Microsoft Corporation

Abstract:

    LiteDisplay indirect display device and per-file monitor leases.

Environment:

    User Mode, UMDF

--*/

#include "Driver.h"
#include "Frames.h"
#include <apiquery2.h>
EVT_WDF_FILE_CLEANUP LiteCleanup;
EVT_IDD_CX_DEVICE_IO_CONTROL LiteControl;
extern "C" bool lite_valid_mode(unsigned,unsigned,unsigned);
extern "C" unsigned lite_action(size_t, size_t, bool);
static const GUID LiteInterface={0x99e33ab4,0x794f,0x4021,{0x95,0x84,0xe3,0x20,0xa1,0x47,0x55,0x65}};

using namespace std;
using namespace Microsoft::IndirectDisp;
using namespace Microsoft::WRL;

#pragma region SampleMonitors

static constexpr DWORD IDD_SAMPLE_MONITOR_COUNT=4;
static const DisplayMode modes[]={
    {1920,1080,60},{1280,720,60},{1600,900,60},{2560,1440,60},{1024,768,60},
    {800,600,30},{1366,768,60},{1440,900,60},{1920,1200,60},{1080,1920,60},
    {3840,2160,60},{1920,1080,30},{1280,720,30}
};
#pragma endregion

#pragma region helpers

static inline void FillSignalInfo(DISPLAYCONFIG_VIDEO_SIGNAL_INFO& Mode, DWORD Width, DWORD Height, DWORD VSync, bool bMonitorMode)
{
    Mode.totalSize.cx = Mode.activeSize.cx = Width;
    Mode.totalSize.cy = Mode.activeSize.cy = Height;

    // See https://docs.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_video_signal_info
    Mode.AdditionalSignalInfo.vSyncFreqDivider = bMonitorMode ? 0 : 1;
    Mode.AdditionalSignalInfo.videoStandard = 255;

    Mode.vSyncFreq.Numerator = VSync;
    Mode.vSyncFreq.Denominator = 1;
    Mode.hSyncFreq.Numerator = VSync * Height;
    Mode.hSyncFreq.Denominator = 1;

    Mode.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE;

    Mode.pixelRate = ((UINT64) VSync) * ((UINT64) Width) * ((UINT64) Height);
}

static IDDCX_MONITOR_MODE CreateIddCxMonitorMode(DWORD Width, DWORD Height, DWORD VSync, IDDCX_MONITOR_MODE_ORIGIN Origin = IDDCX_MONITOR_MODE_ORIGIN_DRIVER)
{
    IDDCX_MONITOR_MODE Mode = {};

    Mode.Size = sizeof(Mode);
    Mode.Origin = Origin;
    FillSignalInfo(Mode.MonitorVideoSignalInfo, Width, Height, VSync, true);

    return Mode;
}

static IDDCX_TARGET_MODE CreateIddCxTargetMode(DWORD Width, DWORD Height, DWORD VSync)
{
    IDDCX_TARGET_MODE Mode = {};

    Mode.Size = sizeof(Mode);
    FillSignalInfo(Mode.TargetVideoSignalInfo.targetVideoSignalInfo, Width, Height, VSync, false);

    return Mode;
}

#pragma endregion

extern "C" DRIVER_INITIALIZE DriverEntry;

EVT_WDF_DRIVER_DEVICE_ADD IddSampleDeviceAdd;
EVT_WDF_DEVICE_D0_ENTRY IddSampleDeviceD0Entry;

EVT_IDD_CX_ADAPTER_INIT_FINISHED IddSampleAdapterInitFinished;
EVT_IDD_CX_ADAPTER_COMMIT_MODES IddSampleAdapterCommitModes;

EVT_IDD_CX_PARSE_MONITOR_DESCRIPTION IddSampleParseMonitorDescription;
EVT_IDD_CX_MONITOR_GET_DEFAULT_DESCRIPTION_MODES IddSampleMonitorGetDefaultModes;
EVT_IDD_CX_MONITOR_QUERY_TARGET_MODES IddSampleMonitorQueryModes;

EVT_IDD_CX_MONITOR_ASSIGN_SWAPCHAIN IddSampleMonitorAssignSwapChain;
EVT_IDD_CX_MONITOR_UNASSIGN_SWAPCHAIN IddSampleMonitorUnassignSwapChain;

struct IndirectDeviceContextWrapper
{
    IndirectDeviceContext* pContext;

    void Cleanup()
    {
        delete pContext;
        pContext = nullptr;
    }
};

struct IndirectMonitorContextWrapper
{
    IndirectMonitorContext* pContext;

    void Cleanup()
    {
        delete pContext;
        pContext = nullptr;
    }
};

// This macro creates the methods for accessing an IndirectDeviceContextWrapper as a context for a WDF object
WDF_DECLARE_CONTEXT_TYPE(IndirectDeviceContextWrapper);

WDF_DECLARE_CONTEXT_TYPE(IndirectMonitorContextWrapper);

extern "C" BOOL WINAPI DllMain(
    _In_ HINSTANCE hInstance,
    _In_ UINT dwReason,
    _In_opt_ LPVOID lpReserved)
{
    UNREFERENCED_PARAMETER(hInstance);
    UNREFERENCED_PARAMETER(lpReserved);
    UNREFERENCED_PARAMETER(dwReason);

    return TRUE;
}

_Use_decl_annotations_
extern "C" NTSTATUS DriverEntry(
    PDRIVER_OBJECT  pDriverObject,
    PUNICODE_STRING pRegistryPath
)
{
    WDF_DRIVER_CONFIG Config;
    NTSTATUS Status;

    WDF_OBJECT_ATTRIBUTES Attributes;
    WDF_OBJECT_ATTRIBUTES_INIT(&Attributes);

    WDF_DRIVER_CONFIG_INIT(&Config,
        IddSampleDeviceAdd
    );

    Status = WdfDriverCreate(pDriverObject, pRegistryPath, &Attributes, &Config, WDF_NO_HANDLE);
    if (!NT_SUCCESS(Status))
    {
        return Status;
    }

    return Status;
}

_Use_decl_annotations_
NTSTATUS IddSampleDeviceAdd(WDFDRIVER Driver, PWDFDEVICE_INIT pDeviceInit)
{
    NTSTATUS Status = STATUS_SUCCESS;
    WDF_PNPPOWER_EVENT_CALLBACKS PnpPowerCallbacks;

    UNREFERENCED_PARAMETER(Driver);

    // Register for power callbacks - in this sample only power-on is needed
    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&PnpPowerCallbacks);
    PnpPowerCallbacks.EvtDeviceD0Entry = IddSampleDeviceD0Entry;
    WdfDeviceInitSetPnpPowerEventCallbacks(pDeviceInit, &PnpPowerCallbacks);

    IDD_CX_CLIENT_CONFIG IddConfig;
    IDD_CX_CLIENT_CONFIG_INIT(&IddConfig);

    // If the driver wishes to handle custom IoDeviceControl requests, it's necessary to use this callback since IddCx
    // redirects IoDeviceControl requests to an internal queue. This sample does not need this.
    IddConfig.EvtIddCxDeviceIoControl = LiteControl;
    WDF_FILEOBJECT_CONFIG files;
    WDF_FILEOBJECT_CONFIG_INIT(&files,nullptr,nullptr,LiteCleanup);
    WdfDeviceInitSetFileObjectConfig(pDeviceInit,&files,WDF_NO_OBJECT_ATTRIBUTES);

    IddConfig.EvtIddCxAdapterInitFinished = IddSampleAdapterInitFinished;

    IddConfig.EvtIddCxParseMonitorDescription = IddSampleParseMonitorDescription;
    IddConfig.EvtIddCxMonitorGetDefaultDescriptionModes = IddSampleMonitorGetDefaultModes;
    IddConfig.EvtIddCxMonitorQueryTargetModes = IddSampleMonitorQueryModes;
    IddConfig.EvtIddCxAdapterCommitModes = IddSampleAdapterCommitModes;
    IddConfig.EvtIddCxMonitorAssignSwapChain = IddSampleMonitorAssignSwapChain;
    IddConfig.EvtIddCxMonitorUnassignSwapChain = IddSampleMonitorUnassignSwapChain;

    Status = IddCxDeviceInitConfig(pDeviceInit, &IddConfig);
    if (!NT_SUCCESS(Status))
    {
        return Status;
    }

    WDF_OBJECT_ATTRIBUTES Attr;
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&Attr, IndirectDeviceContextWrapper);
    Attr.EvtCleanupCallback = [](WDFOBJECT Object)
    {
        // Automatically cleanup the context when the WDF object is about to be deleted
        auto* pContext = WdfObjectGet_IndirectDeviceContextWrapper(Object);
        if (pContext)
        {
            pContext->Cleanup();
        }
    };

    WDFDEVICE Device = nullptr;
    Status = WdfDeviceCreate(&pDeviceInit, &Attr, &Device);
    if (!NT_SUCCESS(Status))
    {
        return Status;
    }

    Status = IddCxDeviceInitialize(Device);
    if (!NT_SUCCESS(Status)) return Status;
    Status = WdfDeviceCreateDeviceInterface(Device,&LiteInterface,nullptr);

    // Create a new device context object and attach it to the WDF device object
    auto* pContext = WdfObjectGet_IndirectDeviceContextWrapper(Device);
    pContext->pContext = new(std::nothrow) IndirectDeviceContext(Device);
    if(!pContext->pContext)return STATUS_INSUFFICIENT_RESOURCES;

    return Status;
}

_Use_decl_annotations_
NTSTATUS IddSampleDeviceD0Entry(WDFDEVICE Device, WDF_POWER_DEVICE_STATE PreviousState)
{
    UNREFERENCED_PARAMETER(PreviousState);

    // This function is called by WDF to start the device in the fully-on power state.

    auto* pContext = WdfObjectGet_IndirectDeviceContextWrapper(Device);
    pContext->pContext->InitAdapter();

    return STATUS_SUCCESS;
}

#pragma region Direct3DDevice

Direct3DDevice::Direct3DDevice(LUID AdapterLuid) : AdapterLuid(AdapterLuid)
{

}

Direct3DDevice::Direct3DDevice()
{
    AdapterLuid = LUID{};
}

HRESULT Direct3DDevice::Init()
{
    // The DXGI factory could be cached, but if a new render adapter appears on the system, a new factory needs to be
    // created. If caching is desired, check DxgiFactory->IsCurrent() each time and recreate the factory if !IsCurrent.
    HRESULT hr = CreateDXGIFactory2(0, IID_PPV_ARGS(&DxgiFactory));
    if (FAILED(hr))
    {
        return hr;
    }

    // Find the specified render adapter
    hr = DxgiFactory->EnumAdapterByLuid(AdapterLuid, IID_PPV_ARGS(&Adapter));
    if (FAILED(hr))
    {
        return hr;
    }

    // Create a D3D device using the render adapter. BGRA support is required by the WHQL test suite.
    hr = D3D11CreateDevice(Adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, &Device, nullptr, &DeviceContext);
    if (FAILED(hr))
    {
        // If creating the D3D device failed, it's possible the render GPU was lost (e.g. detachable GPU) or else the
        // system is in a transient state.
        return hr;
    }

    return S_OK;
}

#pragma endregion

#pragma region SwapChainProcessor

SwapChainProcessor::SwapChainProcessor(IDDCX_SWAPCHAIN hSwapChain, shared_ptr<Direct3DDevice> Device, HANDLE NewFrameEvent, shared_ptr<Mailbox> frames)
    : box(frames), m_hSwapChain(hSwapChain), m_Device(Device), m_hAvailableBufferEvent(NewFrameEvent)
{
    m_hTerminateEvent.Attach(CreateEvent(nullptr, FALSE, FALSE, nullptr));

    // Immediately create and run the swap-chain processing thread, passing 'this' as the thread parameter
    if (m_hTerminateEvent.Get()) m_hThread.Attach(CreateThread(nullptr, 0, RunThread, this, 0, nullptr));
    if (!m_hThread.Get()) WdfObjectDelete(hSwapChain);
}

SwapChainProcessor::~SwapChainProcessor()
{
    // Alert the swap-chain processing thread to terminate
    SetEvent(m_hTerminateEvent.Get());

    if (m_hThread.Get())
    {
        // Wait for the thread to terminate
        WaitForSingleObject(m_hThread.Get(), INFINITE);
    }
}

DWORD CALLBACK SwapChainProcessor::RunThread(LPVOID Argument)
{
    reinterpret_cast<SwapChainProcessor*>(Argument)->Run();
    return 0;
}

void SwapChainProcessor::Run()
{
    // For improved performance, make use of the Multimedia Class Scheduler Service, which will intelligently
    // prioritize this thread for improved throughput in high CPU-load scenarios.
    DWORD AvTask = 0;
    HANDLE AvTaskHandle = AvSetMmThreadCharacteristicsW(L"Distribution", &AvTask);

    RunCore();
    box->reset();

    // Always delete the swap-chain object when swap-chain processing loop terminates in order to kick the system to
    // provide a new swap-chain if necessary.
    WdfObjectDelete((WDFOBJECT)m_hSwapChain);
    m_hSwapChain = nullptr;

    AvRevertMmThreadCharacteristics(AvTaskHandle);
}

using Step = int (*)(size_t);
extern "C" unsigned long long lite_pump(size_t, Step, Step, Step);

void SwapChainProcessor::RunCore()
{
    // Get the DXGI device interface
    ComPtr<IDXGIDevice> DxgiDevice;
    HRESULT hr = m_Device->Device.As(&DxgiDevice);
    if (FAILED(hr))
    {
        return;
    }

    IDARG_IN_SWAPCHAINSETDEVICE SetDevice = {};
    SetDevice.pDevice = DxgiDevice.Get();

    ComPtr<ID3D10Multithread> protection;
    if(FAILED(m_Device->Device.As(&protection))) return;
    protection->SetMultithreadProtected(TRUE);
    hr = IddCxSwapChainSetDevice(m_hSwapChain, &SetDevice);
    if (FAILED(hr))
    {
        return;
    }

    lite_pump(reinterpret_cast<size_t>(this),
        [](size_t p) -> int {
            auto self = reinterpret_cast<SwapChainProcessor*>(p);
            return WaitForSingleObject(self->m_hTerminateEvent.Get(), 0) != WAIT_TIMEOUT;
        },
        [](size_t p) -> int {
            auto chain = reinterpret_cast<SwapChainProcessor*>(p)->m_hSwapChain;
            IDARG_OUT_RELEASEANDACQUIREBUFFER buffer = {};
            HRESULT result = IddCxSwapChainReleaseAndAcquireBuffer(chain, &buffer);
            if (result == E_PENDING) return 1;
            if (FAILED(result)) return -1;
            auto self = reinterpret_cast<SwapChainProcessor*>(p);
            try { self->box->publish(chain,buffer.MetaData,*self->m_Device,self->pool); }
            catch(const std::bad_alloc&) { self->box->reset(); }
            buffer.MetaData.pSurface->Release();
            return FAILED(IddCxSwapChainFinishedProcessingFrame(chain)) ? -1 : 0;
        },
        [](size_t p) -> int {
            auto self = reinterpret_cast<SwapChainProcessor*>(p);
            HANDLE events[] = {self->m_hTerminateEvent.Get(), self->m_hAvailableBufferEvent};
            return WaitForMultipleObjects(2, events, FALSE, INFINITE) == WAIT_OBJECT_0 + 1 ? 0 : -1;
        });
}

#pragma endregion

#pragma region IndirectDeviceContext

IndirectDeviceContext::IndirectDeviceContext(_In_ WDFDEVICE WdfDevice) :
    m_WdfDevice(WdfDevice)
{
    m_Adapter = {};
}

IndirectDeviceContext::~IndirectDeviceContext()
{
}

void IndirectDeviceContext::InitAdapter()
{
    if (m_Adapter) return;
    

    IDDCX_ADAPTER_CAPS AdapterCaps = {};
    AdapterCaps.Size = sizeof(AdapterCaps);

    // Declare basic feature support for the adapter (required)
    AdapterCaps.Flags=IDDCX_ADAPTER_FLAGS_USE_SMALLEST_MODE;
    AdapterCaps.MaxMonitorsSupported = IDD_SAMPLE_MONITOR_COUNT;
    AdapterCaps.EndPointDiagnostics.Size = sizeof(AdapterCaps.EndPointDiagnostics);
    AdapterCaps.EndPointDiagnostics.GammaSupport = IDDCX_FEATURE_IMPLEMENTATION_NONE;
    AdapterCaps.EndPointDiagnostics.TransmissionType = IDDCX_TRANSMISSION_TYPE_WIRED_OTHER;

    // Declare your device strings for telemetry (required)
    AdapterCaps.EndPointDiagnostics.pEndPointFriendlyName = L"LiteDisplay";
    AdapterCaps.EndPointDiagnostics.pEndPointManufacturerName = L"LiteDisplay";
    AdapterCaps.EndPointDiagnostics.pEndPointModelName = L"LiteDisplay 1";

    // Declare your hardware and firmware versions (required)
    IDDCX_ENDPOINT_VERSION Version = {};
    Version.Size = sizeof(Version);
    Version.MajorVer = 1;
    AdapterCaps.EndPointDiagnostics.pFirmwareVersion = &Version;
    AdapterCaps.EndPointDiagnostics.pHardwareVersion = &Version;

    // Initialize a WDF context that can store a pointer to the device context object
    WDF_OBJECT_ATTRIBUTES Attr;
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&Attr, IndirectDeviceContextWrapper);

    IDARG_IN_ADAPTER_INIT AdapterInit = {};
    AdapterInit.WdfDevice = m_WdfDevice;
    AdapterInit.pCaps = &AdapterCaps;
    AdapterInit.ObjectAttributes = &Attr;

    // Start the initialization of the adapter, which will trigger the AdapterFinishInit callback later
    IDARG_OUT_ADAPTER_INIT AdapterInitOut;
    NTSTATUS Status = IddCxAdapterInitAsync(&AdapterInit, &AdapterInitOut);

    if (NT_SUCCESS(Status))
    {
        // Store a reference to the WDF adapter handle
        m_Adapter = AdapterInitOut.AdapterObject;

        // Store the device context object into the WDF object context
        auto* pContext = WdfObjectGet_IndirectDeviceContextWrapper(AdapterInitOut.AdapterObject);
        pContext->pContext = this;
    }
}

// IddCx passes a descriptor, but no monitor handle, to ParseMonitorDescription.
// Publish an immutable copy of the per-slot mode list before IddCxMonitorCreate.
// Never take the device lock in this callback: it can be invoked synchronously.
struct DescriptionModes {
    unsigned preferred;
    unsigned count;
    DisplayMode custom[8];
};
static DescriptionModes parsedModes[IDD_SAMPLE_MONITOR_COUNT]{};
static SRWLOCK descriptionLock = SRWLOCK_INIT;

NTSTATUS IndirectDeviceContext::FinishInit(UINT ConnectorIndex)
{

    WDF_OBJECT_ATTRIBUTES Attr;
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&Attr, IndirectMonitorContextWrapper);
    Attr.EvtCleanupCallback=[](WDFOBJECT obj){ WdfObjectGet_IndirectMonitorContextWrapper(obj)->Cleanup(); };

    IDDCX_MONITOR_INFO MonitorInfo = {};
    MonitorInfo.Size = sizeof(MonitorInfo);
    MonitorInfo.MonitorType = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI;
    MonitorInfo.ConnectorIndex = ConnectorIndex;

    MonitorInfo.MonitorDescription.Size = sizeof(MonitorInfo.MonitorDescription);
    MonitorInfo.MonitorDescription.Type = IDDCX_MONITOR_DESCRIPTION_TYPE_EDID;
    MonitorInfo.MonitorContainerId = {0x48260137+ConnectorIndex,0xa63d,0x4ccb,{0xb9,0x07,0x1e,0x11,0x53,0x4a,0xaa,0x3f}};
    IDARG_IN_MONITORCREATE MonitorCreate = {};
    MonitorCreate.ObjectAttributes = &Attr;
    MonitorCreate.pMonitorInfo = &MonitorInfo;

    auto& slot=slots[ConnectorIndex];
    DescriptionModes snapshot{slot.box->preferred,slot.box->customCount,{}};
    memcpy(snapshot.custom,slot.box->custom,sizeof snapshot.custom);
    AcquireSRWLockExclusive(&descriptionLock);
    parsedModes[ConnectorIndex]=snapshot;
    ReleaseSRWLockExclusive(&descriptionLock);

    const auto arrive=[&](UINT size)->NTSTATUS {
    auto& data=slot.box->descriptor;
    data=lite_monitor::make(ConnectorIndex,size==256);
    MonitorInfo.MonitorDescription.DataSize=size;
    MonitorInfo.MonitorDescription.pData=size ? data.data() : nullptr;
    IDARG_OUT_MONITORCREATE MonitorCreateOut{};
    NTSTATUS Status = IddCxMonitorCreate(m_Adapter, &MonitorCreate, &MonitorCreateOut);
    if (NT_SUCCESS(Status))
    {
        // Create a new monitor context object and attach it to the Idd monitor object
        auto* pMonitorContextWrapper = WdfObjectGet_IndirectMonitorContextWrapper(MonitorCreateOut.MonitorObject);
        pMonitorContextWrapper->pContext = new(std::nothrow) IndirectMonitorContext(MonitorCreateOut.MonitorObject);
        if(!pMonitorContextWrapper->pContext){ WdfObjectDelete(MonitorCreateOut.MonitorObject);return STATUS_INSUFFICIENT_RESOURCES; }

        pMonitorContextWrapper->pContext->box=slot.box;
        IDARG_OUT_MONITORARRIVAL ArrivalOut;
        Status = IddCxMonitorArrival(MonitorCreateOut.MonitorObject, &ArrivalOut);
        if (NT_SUCCESS(Status)) {
            slot.active=MonitorCreateOut.MonitorObject;
            slot.box->target={ArrivalOut.OsAdapterLuid,ArrivalOut.OsTargetId,ConnectorIndex};
        }
        else WdfObjectDelete(MonitorCreateOut.MonitorObject);
    }
    return Status;
    };
    for (UINT bytes : {256u,128u,0u}) {
        NTSTATUS status=arrive(bytes);
        if(NT_SUCCESS(status) || !bytes || status==STATUS_INSUFFICIENT_RESOURCES) return status;
    }
    return STATUS_UNSUCCESSFUL;
}

IndirectMonitorContext::IndirectMonitorContext(_In_ IDDCX_MONITOR Monitor) :
    m_Monitor(Monitor)
{
}

IndirectMonitorContext::~IndirectMonitorContext()
{
    m_ProcessingThread.reset();
    if(box) box->reset();
}

void IndirectMonitorContext::AssignSwapChain(IDDCX_SWAPCHAIN SwapChain, LUID RenderAdapter, HANDLE NewFrameEvent)
{
    m_ProcessingThread.reset();
    if(box) box->reset();

    auto Device = make_shared<Direct3DDevice>(RenderAdapter);
    if (FAILED(Device->Init()))
    {
        // It's important to delete the swap-chain if D3D initialization fails, so that the OS knows to generate a new
        // swap-chain and try again.
        WdfObjectDelete(SwapChain);
    }
    else
    {
        // Create a new swap-chain processing thread
        m_ProcessingThread.reset(new SwapChainProcessor(SwapChain, Device, NewFrameEvent, box));
    }
}

void IndirectMonitorContext::UnassignSwapChain()
{
    // Stop processing the last swap-chain
    m_ProcessingThread.reset();
    if(box) box->reset();
}

#pragma endregion

#pragma region DDI Callbacks

_Use_decl_annotations_
NTSTATUS IddSampleAdapterInitFinished(IDDCX_ADAPTER AdapterObject, const IDARG_IN_ADAPTER_INIT_FINISHED* pInArgs)
{
    // This is called when the OS has finished setting up the adapter for use by the IddCx driver. It's now possible
    // to report attached monitors.

    auto* pDeviceContextWrapper = WdfObjectGet_IndirectDeviceContextWrapper(AdapterObject);
    if (NT_SUCCESS(pInArgs->AdapterInitStatus))
    {
        pDeviceContextWrapper->pContext->ready = true;
    }

    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS IddSampleAdapterCommitModes(IDDCX_ADAPTER AdapterObject, const IDARG_IN_COMMITMODES* pInArgs)
{
    UNREFERENCED_PARAMETER(AdapterObject);
    UNREFERENCED_PARAMETER(pInArgs);

    // For the sample, do nothing when modes are picked - the swap-chain is taken care of by IddCx


    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS IddSampleParseMonitorDescription(const IDARG_IN_PARSEMONITORDESCRIPTION* in, IDARG_OUT_PARSEMONITORDESCRIPTION* out)
{
    const auto& d=in->MonitorDescription;
    if(!d.pData || d.Type!=IDDCX_MONITOR_DESCRIPTION_TYPE_EDID ||
       (d.DataSize!=128 && d.DataSize!=256)) return STATUS_NOT_SUPPORTED;
    const auto* bytes=static_cast<const BYTE*>(d.pData);
    const unsigned slot=unsigned(bytes[10])-1;
    if(slot>=ARRAYSIZE(parsedModes))return STATUS_INVALID_PARAMETER;
    const auto expected=lite_monitor::make(slot,d.DataSize==256);
    if(memcmp(bytes,expected.data(),d.DataSize)!=0)return STATUS_INVALID_PARAMETER;
    AcquireSRWLockShared(&descriptionLock);
    const auto desc=parsedModes[slot];
    ReleaseSRWLockShared(&descriptionLock);
    const unsigned count=ARRAYSIZE(modes)+desc.count;
    if(desc.count>ARRAYSIZE(desc.custom) || desc.preferred>=count)return STATUS_INVALID_PARAMETER;
    out->MonitorModeBufferOutputCount=count;
    out->PreferredMonitorModeIdx=desc.preferred;
    if(!in->MonitorModeBufferInputCount)return STATUS_SUCCESS;
    if(!in->pMonitorModes || in->MonitorModeBufferInputCount<count)return STATUS_BUFFER_TOO_SMALL;
    for(unsigned i=0;i<count;i++){
        const auto m=i<ARRAYSIZE(modes)?modes[i]:desc.custom[i-ARRAYSIZE(modes)];
        const auto origin=i==0 ? IDDCX_MONITOR_MODE_ORIGIN_MONITORDESCRIPTOR : IDDCX_MONITOR_MODE_ORIGIN_DRIVER;
        in->pMonitorModes[i]=CreateIddCxMonitorMode(m.Width,m.Height,m.VSync,origin);
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS IddSampleMonitorGetDefaultModes(IDDCX_MONITOR monitor,const IDARG_IN_GETDEFAULTDESCRIPTIONMODES* in, IDARG_OUT_GETDEFAULTDESCRIPTIONMODES* out)
{
    auto& box=WdfObjectGet_IndirectMonitorContextWrapper(monitor)->pContext->box;
    const UINT count=ARRAYSIZE(modes)+box->customCount;
    out->DefaultMonitorModeBufferOutputCount=count;
    out->PreferredMonitorModeIdx=box->preferred;
    if(in->DefaultMonitorModeBufferInputCount){
        if(in->DefaultMonitorModeBufferInputCount<count)return STATUS_BUFFER_TOO_SMALL;
        for(unsigned i=0;i<count;i++){
            auto m=i<ARRAYSIZE(modes)?modes[i]:box->custom[i-ARRAYSIZE(modes)];
            in->pDefaultMonitorModes[i]=CreateIddCxMonitorMode(m.Width,m.Height,m.VSync);
        }
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS IddSampleMonitorQueryModes(IDDCX_MONITOR monitor,const IDARG_IN_QUERYTARGETMODES* in, IDARG_OUT_QUERYTARGETMODES* out)
{
    auto& box=WdfObjectGet_IndirectMonitorContextWrapper(monitor)->pContext->box;
    const UINT count=ARRAYSIZE(modes)+box->customCount;
    out->TargetModeBufferOutputCount=count;
    if(in->TargetModeBufferInputCount){
        if(in->TargetModeBufferInputCount<count)return STATUS_BUFFER_TOO_SMALL;
        for(unsigned i=0;i<count;i++){
            auto m=i<ARRAYSIZE(modes)?modes[i]:box->custom[i-ARRAYSIZE(modes)];
            in->pTargetModes[i]=CreateIddCxTargetMode(m.Width,m.Height,m.VSync);
        }
    }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS IddSampleMonitorAssignSwapChain(IDDCX_MONITOR MonitorObject, const IDARG_IN_SETSWAPCHAIN* pInArgs)
{
    auto* pMonitorContextWrapper = WdfObjectGet_IndirectMonitorContextWrapper(MonitorObject);
    try { pMonitorContextWrapper->pContext->AssignSwapChain(pInArgs->hSwapChain, pInArgs->RenderAdapterLuid, pInArgs->hNextSurfaceAvailable); }
    catch(const std::bad_alloc&) { WdfObjectDelete(pInArgs->hSwapChain); }
    return STATUS_SUCCESS;
}

_Use_decl_annotations_
NTSTATUS IddSampleMonitorUnassignSwapChain(IDDCX_MONITOR MonitorObject)
{
    auto* pMonitorContextWrapper = WdfObjectGet_IndirectMonitorContextWrapper(MonitorObject);
    pMonitorContextWrapper->pContext->UnassignSwapChain();
    return STATUS_SUCCESS;
}

#pragma endregion

namespace {
struct Identity {
    DWORD session{};
    alignas(DWORD) BYTE user[SECURITY_MAX_SID_SIZE]{};
};
void identify(WDFREQUEST, PVOID context)
{
    HANDLE token;
    if(!IsApiSetImplemented("ext-ms-win-session-wtsapi32-l1-1-0"))return;
    if(!OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &token)) return;
    auto id=static_cast<Identity*>(context);
    alignas(TOKEN_USER) BYTE buf[sizeof(TOKEN_USER)+SECURITY_MAX_SID_SIZE];
    DWORD len,session;
    if(GetTokenInformation(token,TokenSessionId,&session,sizeof session,&len) &&
       GetTokenInformation(token,TokenUser,buf,sizeof buf,&len) &&
       CopySid(sizeof id->user,id->user,reinterpret_cast<TOKEN_USER*>(buf)->User.Sid))
    {
        LPWSTR data=nullptr;
        DWORD bytes=0;
        if(WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE,session,WTSSessionInfoEx,&data,&bytes)){
            auto info=reinterpret_cast<WTSINFOEXW*>(data);
            if(bytes>=sizeof(WTSINFOEXW) && info->Level==1){
                auto& state=info->Data.WTSInfoExLevel1;
                WCHAR account[256],domain[256]; DWORD a=256,b=256;
                SID_NAME_USE kind;
                if(state.SessionState==WTSActive && state.SessionFlags==WTS_SESSIONSTATE_UNLOCK &&
                   LookupAccountSidW(nullptr,id->user,account,&a,domain,&b,&kind) &&
                   !_wcsicmp(account,state.UserName) && !_wcsicmp(domain,state.DomainName))
                    id->session=session;
            }
            WTSFreeMemory(data);
        }
    }
    CloseHandle(token);
}
struct Exclusive {
    SRWLOCK& lock;
    Exclusive(SRWLOCK& l):lock(l) { AcquireSRWLockExclusive(&lock); }
    bool held=true;
    void unlock(){ if(held) { ReleaseSRWLockExclusive(&lock); held=false; } }
    ~Exclusive(){ unlock(); }
};
}

NTSTATUS IndirectDeviceContext::request(WDFFILEOBJECT caller,ULONG code,UINT64 arg,
    BYTE* out,size_t len,size_t& written,PSID user,RECT crop,const UINT* custom,UINT count)
{
    Exclusive hold(lock);
    if(!caller) return STATUS_ACCESS_DENIED;
    if(code==0x22a028){
        // v1 stable prefix: bytes, major, minor, features, slots, presets, custom limit, reserved.
        const UINT caps[]={32,1,0,0x3f,ARRAYSIZE(slots),ARRAYSIZE(modes),8,0};
        if(len<sizeof caps)return STATUS_BUFFER_TOO_SMALL;
        memcpy(out,caps,sizeof caps);written=sizeof caps;return STATUS_SUCCESS;
    }
    UINT available=ARRAYSIZE(slots);
    for(UINT i=0;i<ARRAYSIZE(slots);i++){
        auto& s=slots[i];
        if(!s.owner && available==ARRAYSIZE(slots)) available=i;
        if(s.owner!=caller) continue;
        if(!EqualSid(s.user,user) || s.box->session!=WTSGetActiveConsoleSessionId()) return STATUS_ACCESS_DENIED;
        if(code==0x22a004 && lite_action((size_t)s.owner,(size_t)caller,false)==2) {
            NTSTATUS status=IddCxMonitorDeparture(s.active);
            if(NT_SUCCESS(status)) { s.box->reset(); s={}; }
            return status;
        }
        if(code==0x22a008 && len==sizeof(Target)) {
            memcpy(out,&s.box->target,sizeof(Target)); written=sizeof(Target); return STATUS_SUCCESS;
        }
        if(s.box->displayOnly) return STATUS_NOT_SUPPORTED;
        if(code==0x22a018) return s.box->subscribe(out,len,written,user);
        if(code==0x22a00c || code==0x22a010 || code==0x22a014 || code==0x22a01c || code==0x22a020 || code==0x22a024){
            auto box=s.box;
            hold.unlock();
            if(code==0x22a014) arg=UINT64_MAX;
            return box->read(arg,code,out,len,written,user,crop);
        }
        return STATUS_INVALID_DEVICE_REQUEST;
    }
    const bool passive=(arg & (1ull<<32))!=0;
    arg &= ~(1ull<<32);
    if((code!=0x22a000 && code!=0x22a02c) || count>8 || arg>=ARRAYSIZE(modes)+count)
        return STATUS_INVALID_PARAMETER;
    DisplayMode extras[8]{};
    for(UINT i=0;i<count;i++){
        const auto* p=custom+3*i;
        if(!lite_valid_mode(p[0],p[1],p[2]))return STATUS_INVALID_PARAMETER;
        extras[i]={p[0],p[1],p[2]};
        for(auto& m:modes)if(p[0]==m.Width&&p[1]==m.Height&&p[2]==m.VSync)return STATUS_INVALID_PARAMETER;
        for(UINT j=0;j<i;j++)if(!memcmp(&extras[i],&extras[j],sizeof(DisplayMode)))return STATUS_INVALID_PARAMETER;
    }
    if(available>=ARRAYSIZE(slots)) return STATUS_DEVICE_BUSY;
    if(!ready) return STATUS_DEVICE_NOT_READY;
    auto& slot=slots[available];
    slot.box=make_shared<Mailbox>(WTSGetActiveConsoleSessionId(),(UINT)arg,passive);
    slot.box->customCount=count;
    memcpy(slot.box->custom,extras,sizeof extras);
    CopySid(sizeof slot.user,slot.user,user);
    auto status=FinishInit(available);
    if(NT_SUCCESS(status)) slot.owner=caller;
    else slot={};
    return status;
}
void IndirectDeviceContext::cleanup(WDFFILEOBJECT caller)
{
    Exclusive hold(lock);
    for(auto& s:slots) if(caller && s.owner==caller) {
        if(NT_SUCCESS(IddCxMonitorDeparture(s.active))) { s.box->reset(); s={}; }
        else s.owner=reinterpret_cast<WDFFILEOBJECT>(~size_t(0));
    }
}
void LiteControl(WDFDEVICE device,WDFREQUEST request,size_t outLen,size_t inLen,ULONG code)
{
    NTSTATUS status=STATUS_ACCESS_DENIED;
    size_t written=0;
    Identity id{};
    if(NT_SUCCESS(WdfRequestImpersonate(request,SecurityImpersonation,identify,&id)) &&
       id.session && id.session!=0xffffffff && id.session==WTSGetActiveConsoleSessionId()) {
        BYTE* out=nullptr; UINT64* in=nullptr;
        RECT crop{};
        UINT options[28]{};
        UINT count=0;
        if(code==0x22a02c){
            if(inLen<28 || inLen>sizeof options || !NT_SUCCESS(WdfRequestRetrieveInputBuffer(request,inLen,(void**)&in,nullptr))){
                WdfRequestComplete(request,STATUS_INVALID_PARAMETER);return;
            }
            memcpy(options,in,inLen);
            count=options[3];
            if(options[2]!=1 || count==0 || count>8 || inLen!=16+count*12){
                WdfRequestComplete(request,STATUS_INVALID_PARAMETER);return;
            }
            inLen=8;
        }
        if(code==0x22a024){
            if(inLen!=24 || !NT_SUCCESS(WdfRequestRetrieveInputBuffer(request,24,(void**)&in,nullptr))){
                WdfRequestComplete(request,STATUS_INVALID_PARAMETER);
                return;
            }
            memcpy(&crop,in+1,sizeof crop);
            inLen=8;
        }
        if((inLen==0 || (inLen==8 && NT_SUCCESS(WdfRequestRetrieveInputBuffer(request,8,(void**)&in,nullptr)))) &&
            (!outLen || NT_SUCCESS(WdfRequestRetrieveOutputBuffer(request,outLen,(void**)&out,nullptr))))
            try { status=WdfObjectGet_IndirectDeviceContextWrapper(device)->pContext->request(
                WdfRequestGetFileObject(request),code,in?*in:0,out,outLen,written,id.user,crop,options+4,count); } catch(const std::bad_alloc&) { status=STATUS_INSUFFICIENT_RESOURCES; written=0; }
    }
    WdfRequestCompleteWithInformation(request,status,written);
}
void LiteCleanup(WDFFILEOBJECT file)
{
    auto ctx=WdfObjectGet_IndirectDeviceContextWrapper(WdfFileObjectGetDevice(file))->pContext;
    if(ctx) ctx->cleanup(file);
}

