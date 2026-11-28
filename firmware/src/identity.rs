//! Factory eFuse MAC identifies the controller, not the attached ESC or motor.
#[allow(unsafe_code)]
pub fn factory_id() -> Option<String> {
    let mut mac = [0u8; 6];
    // ESP-IDF v5.3.3 esp_mac.h: writes exactly six bytes to a valid buffer.
    let result = unsafe { esp_idf_sys::esp_efuse_mac_get_default(mac.as_mut_ptr()) };
    (result == esp_idf_sys::ESP_OK)
        .then(|| mac.iter().map(|b| format!("{b:02x}")).collect::<String>())
}
