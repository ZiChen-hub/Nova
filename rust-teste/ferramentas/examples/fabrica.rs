//! Prova do EndDraw 88990012 (D2DERR_WRONG_FACTORY) do Shell: desenha uma geometria do app2d::d2d() num contexto
//! da GPU criado (a) de uma fábrica própria, como era, e (b) da mesma fábrica, como ficou no ui.rs.
//!   cargo run --release -p nova-ferramentas --example fabrica
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Direct3D::*;
use comum::windows::Win32::Graphics::Direct3D11::*;
use comum::windows::Win32::Graphics::Dxgi::Common::*;
use comum::windows::Win32::Graphics::Dxgi::*;

unsafe fn tenta(f1: &ID2D1Factory1, dxgi: &IDXGIDevice) -> String {
    let dev = f1.CreateDevice(dxgi).unwrap();
    let dc = dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        ..Default::default()
    };
    let bmp = dc.CreateBitmap(D2D_SIZE_U { width: 64, height: 64 }, None, 0, &props).unwrap();
    dc.SetTarget(&bmp);
    dc.BeginDraw();
    let br = dc.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }, None).unwrap();
    // como a ilha, a Central e a prateleira do Leopard: a geometria vem do ui::d2d() (= app2d::d2d())
    let g = comum::app2d::d2d()
        .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 4.0, top: 4.0, right: 60.0, bottom: 60.0 }, radiusX: 8.0, radiusY: 8.0 })
        .unwrap();
    dc.FillGeometry(&g, &br, None);
    match dc.EndDraw(None, None) {
        Ok(()) => "EndDraw ok".into(),
        Err(e) => format!("EndDraw {:08X}", e.code().0 as u32),
    }
}

fn main() {
    unsafe {
        comum::app2d::init();
        let mut d3d = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).unwrap();
        let dxgi: IDXGIDevice = d3d.unwrap().cast().unwrap();
        let propria: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
        println!("antes (fábrica própria):   {}", tenta(&propria, &dxgi));
        let mesma: ID2D1Factory1 = comum::app2d::d2d().cast().unwrap();
        println!("agora (mesma do ui::d2d): {}", tenta(&mesma, &dxgi));
    }
}
