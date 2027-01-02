//! Native `Windows.Graphics.Capture` monitor & single-window capture session using
//! `IGraphicsCaptureItemInterop::{CreateForMonitor, CreateForWindow}` +
//! `Direct3D11CaptureFramePool::CreateFreeThreaded` + D3D11 staging texture copy to tightly
//! packed CPU BGRA frames.

#[cfg(target_os = "windows")]
mod win_wgc {
    use core::ffi::c_void;
    use windows::core::{factory, Interface};
    use windows::Graphics::Capture::{
        Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
        D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::Graphics::Gdi::HMONITOR;
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    struct WgcInner {
        d3d_device: ID3D11Device,
        d3d_context: ID3D11DeviceContext,
        winrt_device: IDirect3DDevice,
        frame_pool: Direct3D11CaptureFramePool,
        session: GraphicsCaptureSession,
        pool_size: SizeInt32,
        staging: Option<ID3D11Texture2D>,
        staging_size: (u32, u32),
    }

    enum CaptureTargetKind {
        Monitor(isize),
        Window(isize, bool),
    }

    pub struct WgcMonitorCapture {
        // All COM/WinRT handles live inside `inner` so `Drop::drop` can close and release
        // every single D3D11/WinRT interface strictly BEFORE calling `RoUninitialize()`.
        inner: Option<WgcInner>,
        ro_initialized: bool,
    }

    impl WgcMonitorCapture {
        pub fn start_for_monitor(hmonitor: isize) -> Result<Self, String> {
            if hmonitor == 0 {
                return Err("Invalid null HMONITOR for WGC capture".to_string());
            }
            Self::start_target(CaptureTargetKind::Monitor(hmonitor))
        }

        /// Starts a true App-Locked single-window capture using `CreateForWindow(HWND)`.
        /// Captures ONLY that window's DWM surface — Alt+Tabbing to other windows never leaks.
        pub fn start_for_window(hwnd: isize, include_cursor: bool) -> Result<Self, String> {
            if hwnd == 0 {
                return Err("Invalid null HWND for WGC window capture".to_string());
            }
            Self::start_target(CaptureTargetKind::Window(hwnd, include_cursor))
        }

        fn start_target(target: CaptureTargetKind) -> Result<Self, String> {
            let ro_initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };

            match Self::init_inner(target) {
                Ok(inner) => Ok(Self {
                    inner: Some(inner),
                    ro_initialized,
                }),
                Err(err) => {
                    if ro_initialized {
                        unsafe { RoUninitialize() };
                    }
                    Err(err)
                }
            }
        }

        fn init_inner(target: CaptureTargetKind) -> Result<WgcInner, String> {
            let (d3d_device, d3d_context) = create_d3d11_device()?;
            let dxgi_device: IDXGIDevice = d3d_device
                .cast()
                .map_err(|e| format!("Failed to cast ID3D11Device to IDXGIDevice: {e}"))?;

            let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) }
                .map_err(|e| format!("CreateDirect3D11DeviceFromDXGIDevice failed: {e}"))?;
            let winrt_device: IDirect3DDevice = inspectable
                .cast()
                .map_err(|e| format!("Failed to cast to IDirect3DDevice: {e}"))?;

            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                .map_err(|e| format!("IGraphicsCaptureItemInterop factory failed: {e}"))?;

            let (item, include_cursor): (GraphicsCaptureItem, bool) = match target {
                CaptureTargetKind::Monitor(hmonitor) => {
                    let it = unsafe {
                        interop.CreateForMonitor(HMONITOR(hmonitor as *mut c_void))
                    }
                    .map_err(|e| format!("CreateForMonitor failed for HMONITOR {hmonitor}: {e}"))?;
                    (it, true)
                }
                CaptureTargetKind::Window(hwnd, cursor) => {
                    let it = unsafe { interop.CreateForWindow(HWND(hwnd as *mut c_void)) }
                        .map_err(|e| format!("CreateForWindow failed for HWND {hwnd}: {e}"))?;
                    (it, cursor)
                }
            };

            let size = item
                .Size()
                .map_err(|e| format!("GraphicsCaptureItem::Size failed: {e}"))?;
            if size.Width <= 0 || size.Height <= 0 {
                return Err(format!(
                    "WGC capture item reported invalid size {}x{}",
                    size.Width, size.Height
                ));
            }

            let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                size,
            )
            .map_err(|e| format!("Direct3D11CaptureFramePool::CreateFreeThreaded failed: {e}"))?;

            let session = frame_pool
                .CreateCaptureSession(&item)
                .map_err(|e| format!("CreateCaptureSession failed: {e}"))?;

            // Best-effort border suppression (Win11 / Win10 21H2+) & cursor toggle
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetIsCursorCaptureEnabled(include_cursor);

            session
                .StartCapture()
                .map_err(|e| format!("GraphicsCaptureSession::StartCapture failed: {e}"))?;

            Ok(WgcInner {
                d3d_device,
                d3d_context,
                winrt_device,
                frame_pool,
                session,
                pool_size: size,
                staging: None,
                staging_size: (0, 0),
            })
        }

        pub fn size(&self) -> (u32, u32) {
            let Some(inner) = self.inner.as_ref() else {
                return (0, 0);
            };
            (
                inner.pool_size.Width.max(0) as u32,
                inner.pool_size.Height.max(0) as u32,
            )
        }

        /// Polls the free-threaded WGC frame pool for the freshest available frame and copies
        /// tightly packed top-down BGRA pixels into `out_bgra`. Returns `Ok(None)` if no new
        /// desktop frame arrived since the last poll (caller may re-use the previous frame).
        pub fn poll_frame(&mut self, out_bgra: &mut Vec<u8>) -> Result<Option<(u32, u32)>, String> {
            let Some(inner) = self.inner.as_mut() else {
                return Ok(None);
            };

            let Ok(mut latest) = inner.frame_pool.TryGetNextFrame() else {
                return Ok(None);
            };

            // Drain any queued older frames so we always encode the freshest desktop image
            while let Ok(newer) = inner.frame_pool.TryGetNextFrame() {
                let _ = latest.Close();
                latest = newer;
            }

            let content_size = latest
                .ContentSize()
                .map_err(|e| format!("Frame ContentSize failed: {e}"))?;
            if content_size.Width != inner.pool_size.Width
                || content_size.Height != inner.pool_size.Height
            {
                if content_size.Width > 0 && content_size.Height > 0 {
                    let _ = inner.frame_pool.Recreate(
                        &inner.winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        content_size,
                    );
                    inner.pool_size = content_size;
                }
            }

            let surface = latest
                .Surface()
                .map_err(|e| format!("Frame Surface failed: {e}"))?;
            let access: IDirect3DDxgiInterfaceAccess = surface
                .cast()
                .map_err(|e| format!("Surface -> IDirect3DDxgiInterfaceAccess failed: {e}"))?;
            let texture: ID3D11Texture2D = unsafe { access.GetInterface() }
                .map_err(|e| format!("GetInterface<ID3D11Texture2D> failed: {e}"))?;

            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe {
                texture.GetDesc(&mut desc);
            }
            let w = desc.Width;
            let h = desc.Height;
            if w == 0 || h == 0 {
                let _ = latest.Close();
                return Ok(None);
            }

            if inner.staging.is_none() || inner.staging_size != (w, h) {
                let mut staging_desc = desc;
                staging_desc.Usage = D3D11_USAGE_STAGING;
                staging_desc.BindFlags = 0;
                staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                staging_desc.MiscFlags = 0;
                let mut staging_tex: Option<ID3D11Texture2D> = None;
                unsafe {
                    inner
                        .d3d_device
                        .CreateTexture2D(&staging_desc, None, Some(&mut staging_tex))
                        .map_err(|e| format!("CreateTexture2D staging failed: {e}"))?;
                }
                inner.staging = staging_tex;
                inner.staging_size = (w, h);
            }

            let staging = inner
                .staging
                .as_ref()
                .ok_or_else(|| "Staging texture missing".to_string())?;

            unsafe {
                inner.d3d_context.CopyResource(staging, &texture);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                inner
                    .d3d_context
                    .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .map_err(|e| format!("D3D11 Map(READ) failed: {e}"))?;

                let row_bytes = (w as usize) * 4;
                let total_bytes = row_bytes * (h as usize);
                if out_bgra.len() != total_bytes {
                    out_bgra.resize(total_bytes, 0);
                }

                let src_base = mapped.pData as *const u8;
                let pitch = mapped.RowPitch as usize;
                for y in 0..(h as usize) {
                    let src_row = std::slice::from_raw_parts(src_base.add(y * pitch), row_bytes);
                    let dst_row = &mut out_bgra[y * row_bytes..(y + 1) * row_bytes];
                    dst_row.copy_from_slice(src_row);
                }

                inner.d3d_context.Unmap(staging, 0);
            }

            let _ = latest.Close();
            Ok(Some((w, h)))
        }
    }

    impl Drop for WgcMonitorCapture {
        fn drop(&mut self) {
            if let Some(inner) = self.inner.take() {
                let _ = inner.session.Close();
                let _ = inner.frame_pool.Close();
                // Drop every D3D11/WinRT interface strictly BEFORE RoUninitialize().
                drop(inner);
            }
            if self.ro_initialized {
                unsafe {
                    RoUninitialize();
                }
                self.ro_initialized = false;
            }
        }
    }

    fn create_d3d11_device() -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
        let levels = [D3D_FEATURE_LEVEL_11_0];
        for driver_type in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let res = unsafe {
                D3D11CreateDevice(
                    None,
                    driver_type,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            if res.is_ok() {
                if let (Some(dev), Some(ctx)) = (device, context) {
                    return Ok((dev, ctx));
                }
            }
        }
        Err("Failed to create D3D11 device (both Hardware and WARP unavailable)".to_string())
    }
}

#[cfg(target_os = "windows")]
pub use win_wgc::WgcMonitorCapture;

#[cfg(not(target_os = "windows"))]
pub struct WgcMonitorCapture;

#[cfg(not(target_os = "windows"))]
impl WgcMonitorCapture {
    pub fn start_for_monitor(_hmonitor: isize) -> Result<Self, String> {
        Err("Windows.Graphics.Capture is only supported on Windows".to_string())
    }
    pub fn start_for_window(_hwnd: isize, _include_cursor: bool) -> Result<Self, String> {
        Err("Windows.Graphics.Capture is only supported on Windows".to_string())
    }
    pub fn size(&self) -> (u32, u32) {
        (0, 0)
    }
    pub fn poll_frame(&mut self, _out_bgra: &mut Vec<u8>) -> Result<Option<(u32, u32)>, String> {
        Ok(None)
    }
}
