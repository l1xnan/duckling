/// Left mouse button, sampled outside the webview so a tab drag can
/// continue after the pointer leaves the window.
#[tauri::command]
pub fn pointer_left_down() -> Option<bool> {
  #[cfg(windows)]
  {
    Some(windows_left_down())
  }
  #[cfg(target_os = "macos")]
  {
    macos_left_down()
  }
  #[cfg(not(any(windows, target_os = "macos")))]
  {
    None
  }
}

#[cfg(windows)]
fn windows_left_down() -> bool {
  #[link(name = "user32")]
  unsafe extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
  }
  // VK_LBUTTON. The high bit is set while the button is held.
  unsafe { GetAsyncKeyState(0x01) < 0 }
}

#[cfg(target_os = "macos")]
fn macos_left_down() -> Option<bool> {
  use std::ffi::c_void;

  #[link(name = "objc")]
  unsafe extern "C" {
    fn objc_getClass(name: *const u8) -> *mut c_void;
    fn sel_registerName(name: *const u8) -> *mut c_void;
    fn objc_msgSend(receiver: *mut c_void, selector: *mut c_void) -> usize;
  }

  unsafe {
    let class = objc_getClass(b"NSEvent\0".as_ptr());
    if class.is_null() {
      return None;
    }
    let selector = sel_registerName(b"pressedMouseButtons\0".as_ptr());
    let mask = objc_msgSend(class, selector);
    Some(mask & 1 != 0)
  }
}
