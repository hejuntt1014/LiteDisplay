#pragma once
#include <mutex>
#include <wtsapi32.h>
#include <sddl.h>
#include <d3d10.h>
#include <array>
#include "MonitorDescription.h"

namespace Microsoft::IndirectDisp {
using Microsoft::WRL::ComPtr;
struct Target {
    LUID luid;
    UINT target, slot;
};
struct Packet {
    UINT64 sequence, qpc;
    UINT width, height, presentation, dirty;
    LUID render;
    WCHAR name[64];
};
static_assert(sizeof(Packet)==168);

struct PatchPacket {
    Packet packet;
    RECT area;
    UINT64 epoch;
};
static_assert(sizeof(PatchPacket)==192);

// The atlas uses fixed 64x64 cells. Edge tiles shift inwards so no
// padding or uninitialised GPU memory is ever exposed to the consumer.
struct TileMap {
    UINT count=0, columns=0;
    BYTE cells[64][2]{};
    UINT rows()const {return columns ? (count+columns-1)/columns : 0;}
};
struct TiledPacket {
    PatchPacket base;
    TileMap tiles;
};
static_assert(sizeof(TiledPacket)==328);

struct SignalInfo {
    UINT version;
    UINT modes;
    WCHAR name[64];
};
static_assert(sizeof(SignalInfo)==136);

struct OwnerAccess {
    alignas(ACL) BYTE storage[512];
    SECURITY_DESCRIPTOR descriptor;
    SECURITY_ATTRIBUTES attributes{sizeof(SECURITY_ATTRIBUTES),&descriptor,FALSE};
    bool init(PSID sid,DWORD rights) {
        PACL acl=reinterpret_cast<PACL>(storage);
        return InitializeAcl(acl,sizeof storage,ACL_REVISION) &&
            AddAccessAllowedAce(acl,ACL_REVISION,rights,sid) &&
            InitializeSecurityDescriptor(&descriptor,SECURITY_DESCRIPTOR_REVISION) &&
            SetSecurityDescriptorDacl(&descriptor,TRUE,acl,FALSE);
    }
};

inline bool randomName(WCHAR (&name)[64]) {
    GUID id;
    if(FAILED(CoCreateGuid(&id))) return false;
    wcscpy_s(name,L"Global\\LiteDisplay-");
    return StringFromGUID2(id,name+19,45)!=0;
}

// The OS hint only applies to the immediate predecessor. Moves, gaps, a
// new swap chain or a malformed hint require independent full snapshots.
inline RECT damage(IDDCX_SWAPCHAIN chain,const IDDCX_METADATA& meta,LONG width,LONG height,TileMap& map) {
    const RECT full{0,0,width,height};
    RECT rects[256];
    if(meta.MoveRegionCount || !meta.DirtyRectCount || meta.DirtyRectCount>ARRAYSIZE(rects)) return full;
    IDARG_IN_GETDIRTYRECTS in{meta.DirtyRectCount,rects};
    IDARG_OUT_GETDIRTYRECTS out{};
    if(IddCxSwapChainGetDirtyRects(chain,&in,&out)!=S_OK || out.DirtyRectOutCount!=meta.DirtyRectCount) return full;
    RECT bound{width,height,0,0};
    UINT64 seen[64]{};
    bool sparse=width>=64 && height>=64 && out.DirtyRectOutCount>1;
    TileMap candidate{};
    for(UINT n=0;n<out.DirtyRectOutCount;n++) {
        auto r=rects[n];
        if(r.left<0 || r.top<0 || r.left>=r.right || r.top>=r.bottom || r.right>width || r.bottom>height)
            return full;
        if(sparse){
            for(LONG y=r.top/64;sparse && y<=(r.bottom-1)/64;y++){
                for(LONG x=r.left/64;x<=(r.right-1)/64;x++){
                    const UINT64 bit=UINT64(1)<<x;
                    if(seen[y]&bit)continue;
                    if(candidate.count>=64){sparse=false;break;}
                    seen[y]|=bit;
                    candidate.cells[candidate.count][0]=BYTE(x);
                    candidate.cells[candidate.count++][1]=BYTE(y);
                }
            }
        }
        bound.left=std::min(bound.left,r.left);
        bound.top=std::min(bound.top,r.top);
        bound.right=std::max(bound.right,r.right);
        bound.bottom=std::max(bound.bottom,r.bottom);
    }
    if(sparse && candidate.count>1){
        candidate.columns=std::min(8u,candidate.count);
        const UINT packed=candidate.columns*candidate.rows()*4096;
        if(packed*4<UINT((bound.right-bound.left)*(bound.bottom-bound.top))*3) map=candidate;
    }
    return bound;
}

struct Snapshot {
    ComPtr<ID3D11Texture2D> image;
    Packet header{};
    RECT changed{};
    TileMap tiles{};
};
struct Mailbox {
    lite_monitor::Block descriptor{};
    DWORD session;
    bool displayOnly;
    UINT preferred;
    // Immutable from monitor creation through departure. One list per file.
    UINT customCount=0;
    DisplayMode custom[8]{};
    Target target{};
    std::mutex guard;
    UINT64 counter=0, generation=0;
    std::shared_ptr<Snapshot> latest;
    std::mutex readLock;
    HANDLE exported=nullptr;
    HANDLE event=nullptr;
    SignalInfo signal{};
    NTSTATUS subscribe(BYTE* out, size_t len, size_t& written, PSID user) {
        if(len!=sizeof signal) return STATUS_INVALID_PARAMETER;
        std::lock_guard l(guard);
        if(!event){
            signal.version=2;
            signal.modes=13+customCount;
            OwnerAccess access;
            if(!access.init(user,SYNCHRONIZE) || !randomName(signal.name)) return STATUS_ACCESS_DENIED;
            event=CreateEventW(&access.attributes,FALSE,FALSE,signal.name);
            if(!event) return STATUS_NOT_SUPPORTED;
            if(GetLastError()==ERROR_ALREADY_EXISTS){
                CloseHandle(event); event=nullptr;
                return STATUS_OBJECT_NAME_COLLISION;
            }
        }
        memcpy(out,&signal,sizeof signal); written=sizeof signal;
        return STATUS_SUCCESS;
    }
    explicit Mailbox(DWORD sid, UINT mode, bool passive):session(sid),displayOnly(passive),preferred(mode){}
    ~Mailbox(){ if(event) CloseHandle(event); if(exported) CloseHandle(exported); }
    void reset() {
        std::lock_guard l(guard);
        latest.reset(); ++generation;
        if(event) SetEvent(event);
    }
    void publish(IDDCX_SWAPCHAIN chain,const IDDCX_METADATA& meta, Direct3DDevice& gpu,
                 std::array<std::shared_ptr<Snapshot>,3>& pool) {
        if(displayOnly) return;
        if (meta.HwProtectedSurface || session!=WTSGetActiveConsoleSessionId()) return reset();
        ComPtr<ID3D11Texture2D> src;
        if (FAILED(meta.pSurface->QueryInterface(IID_PPV_ARGS(&src)))) return reset();
        D3D11_TEXTURE2D_DESC d;
        src->GetDesc(&d);
        if (d.Format!=DXGI_FORMAT_B8G8R8A8_UNORM || d.SampleDesc.Count!=1 ||
            d.MipLevels!=1 || d.ArraySize!=1 || d.Width>4096 || d.Height>4096 ||
            (d.MiscFlags & (D3D11_RESOURCE_MISC_HW_PROTECTED | D3D11_RESOURCE_MISC_RESTRICTED_CONTENT)))
            return reset();
        if(!meta.DirtyRectCount && !meta.MoveRegionCount) {
            std::lock_guard l(guard);
            if(latest && latest->header.presentation==meta.PresentationFrameNumber) return;
        }
        TileMap tiles{};
        const auto delta=damage(chain,meta,d.Width,d.Height,tiles);
        auto contiguous=[&]{
            return latest && latest->header.presentation+1u==meta.PresentationFrameNumber &&
                latest->header.width==d.Width && latest->header.height==d.Height;
        };
        auto publishHeader=[&](Snapshot& frame){
            frame.header={++counter,meta.PresentDisplayQPCTime,d.Width,d.Height,
                meta.PresentationFrameNumber,meta.DirtyRectCount,gpu.AdapterLuid};
            if(event) SetEvent(event);
        };
        // All new reader references are taken under guard. With only the
        // pool and latest as owners, the private copy is free for an update.
        // Published textures have independent storage and are never rewritten.
        {
            std::lock_guard l(guard);
            if(contiguous() && latest.use_count()==2) {
                D3D11_BOX region{UINT(delta.left),UINT(delta.top),0,UINT(delta.right),UINT(delta.bottom),1};
                gpu.DeviceContext->CopySubresourceRegion(latest->image.Get(),0,
                    delta.left,delta.top,0,src.Get(),0,&region);
                gpu.DeviceContext->Flush();
                latest->changed=delta;
                latest->tiles=tiles;
                publishHeader(*latest);
                return;
            }
        }
        for(auto& frame:pool) {
            if (frame && frame.use_count()>1) continue;
            if(!frame || frame->header.width!=d.Width || frame->header.height!=d.Height) {
                frame=std::make_shared<Snapshot>();
                d.Usage=D3D11_USAGE_DEFAULT;
                d.BindFlags=d.MiscFlags=d.CPUAccessFlags=0;
                if(FAILED(gpu.Device->CreateTexture2D(&d,nullptr,&frame->image))) {
                    frame.reset(); return reset();
                }
            }
            gpu.DeviceContext->CopyResource(frame->image.Get(),src.Get());
            gpu.DeviceContext->Flush();
            std::lock_guard l(guard);
            frame->tiles=contiguous()?tiles:TileMap{};
            frame->changed=contiguous() ? delta : RECT{0,0,LONG(d.Width),LONG(d.Height)};
            latest=frame;
            publishHeader(*frame);
            return;
        }
    }
    NTSTATUS read(UINT64 after, ULONG code, BYTE* out, size_t capacity, size_t& written, PSID user,RECT crop) {
        const bool atlas=code==0x22a020, regionOnly=code==0x22a024;
        const bool patches=code==0x22a01c || atlas || regionOnly;
        const bool share=code==0x22a010 || patches;
        std::lock_guard serialize(readLock);
        std::shared_ptr<Snapshot> frame;
        UINT64 start;
        { std::lock_guard l(guard); frame=latest; start=generation; }
        if(!frame) return STATUS_DEVICE_NOT_READY;
        auto h=frame->header;
        if(capacity<(atlas?sizeof(TiledPacket):patches?sizeof(PatchPacket):sizeof h)) return STATUS_BUFFER_TOO_SMALL;
        RECT area{0,0,LONG(h.width),LONG(h.height)};
        TileMap tiles{};
        bool unchanged=false;
        if(regionOnly) {
            if(crop.left<0 || crop.top<0 || crop.right<=crop.left || crop.bottom<=crop.top ||
                crop.right>LONG(h.width) || crop.bottom>LONG(h.height))return STATUS_INVALID_PARAMETER;
            area=crop;
            if(after && after+1==h.sequence){
                const RECT& r=frame->changed;
                unchanged=r.left>=crop.right || r.top>=crop.bottom || r.right<=crop.left || r.bottom<=crop.top;
            }
        }else if(patches && after && h.sequence==after+1){
            area=frame->changed;
            if(atlas)tiles=frame->tiles;
        }
        if(!unchanged && after!=UINT64_MAX && h.sequence!=after) {
            ComPtr<ID3D11Device> dev;
            ComPtr<ID3D11DeviceContext> ctx;
            frame->image->GetDevice(&dev);
            dev->GetImmediateContext(&ctx);
            D3D11_TEXTURE2D_DESC d;
            frame->image->GetDesc(&d);
            if(share) {
                if(!randomName(h.name)) return STATUS_UNSUCCESSFUL;
                d.Width=tiles.count?tiles.columns*64:area.right-area.left;
                d.Height=tiles.count?tiles.rows()*64:area.bottom-area.top;
                d.MiscFlags=D3D11_RESOURCE_MISC_SHARED_NTHANDLE|D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX;
                d.BindFlags=D3D11_BIND_SHADER_RESOURCE;
                ComPtr<ID3D11Texture2D> texture;
                ComPtr<IDXGIResource1> resource;
                ComPtr<IDXGIKeyedMutex> sync;
                if(FAILED(dev->CreateTexture2D(&d,nullptr,&texture)) || FAILED(texture.As(&sync)) ||
                    FAILED(texture.As(&resource)) || sync->AcquireSync(0,0)!=S_OK) return STATUS_NOT_SUPPORTED;
                if(tiles.count){
                    for(UINT i=0;i<tiles.rows()*tiles.columns;i++){
                        const auto& c=tiles.cells[std::min(i,tiles.count-1)];
                        const auto x=std::min(UINT(c[0])*64,h.width-64);
                        const auto y=std::min(UINT(c[1])*64,h.height-64);
                        D3D11_BOX region{x,y,0,x+64,y+64,1};
                        ctx->CopySubresourceRegion(texture.Get(),0,i%tiles.columns*64,i/tiles.columns*64,0,frame->image.Get(),0,&region);
                    }
                }else{
                    D3D11_BOX region{UINT(area.left),UINT(area.top),0,UINT(area.right),UINT(area.bottom),1};
                    ctx->CopySubresourceRegion(texture.Get(),0,0,0,0,frame->image.Get(),0,&region);
                }
                if(FAILED(sync->ReleaseSync(1))) return STATUS_UNSUCCESSFUL;
                OwnerAccess access;
                if(!access.init(user,DXGI_SHARED_RESOURCE_READ)) return STATUS_ACCESS_DENIED;
                if(exported) { CloseHandle(exported); exported=nullptr; }
                if(FAILED(resource->CreateSharedHandle(&access.attributes,DXGI_SHARED_RESOURCE_READ,h.name,&exported)))
                    return STATUS_NOT_SUPPORTED;
            } else {
                size_t bytes=size_t(d.Width)*d.Height*4;
                if(capacity<sizeof h+bytes) return STATUS_BUFFER_TOO_SMALL;
                d.Usage=D3D11_USAGE_STAGING;
                d.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
                ComPtr<ID3D11Texture2D> stage;
                if(FAILED(dev->CreateTexture2D(&d,nullptr,&stage))) return STATUS_INSUFFICIENT_RESOURCES;
                ctx->CopyResource(stage.Get(),frame->image.Get());
                ctx->Flush();
                D3D11_MAPPED_SUBRESOURCE map;
                for(int i=0;;i++){
                    auto hr=ctx->Map(stage.Get(),0,D3D11_MAP_READ,D3D11_MAP_FLAG_DO_NOT_WAIT,&map);
                    if(SUCCEEDED(hr)) break;
                    if(hr!=DXGI_ERROR_WAS_STILL_DRAWING || i>=60) return STATUS_IO_TIMEOUT;
                    Sleep(1);
                }
                for(UINT y=0;y<d.Height;y++)
                    memcpy(out+sizeof h+y*d.Width*4,(BYTE*)map.pData+y*map.RowPitch,d.Width*4);
                ctx->Unmap(stage.Get(),0);
                written=bytes;
            }
        }
        { std::lock_guard l(guard); if(!latest || start!=generation || session!=WTSGetActiveConsoleSessionId()){
            written=0;return STATUS_DEVICE_NOT_READY;
        }}
        if(atlas){
            TiledPacket result{{h,area,start},tiles};
            memcpy(out,&result,sizeof result);
            written=sizeof result;
            return STATUS_SUCCESS;
        }
        if(patches){
            PatchPacket result{h,area,start};
            memcpy(out,&result,sizeof result);
            written=sizeof result;
            return STATUS_SUCCESS;
        }
        memcpy(out,&h,sizeof h);
        written+=sizeof h;
        return STATUS_SUCCESS;
    }
};
}


