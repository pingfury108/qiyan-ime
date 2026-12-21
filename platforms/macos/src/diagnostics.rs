//! Low-frequency lifecycle diagnostics. Never pass keystrokes, preedit,
//! candidates or committed text here. NSLog reaches the macOS unified log even
//! when imklaunchagent discards the executable's standard error.

use objc2_foundation::NSString;

#[link(name = "Foundation", kind = "framework")]
extern "C" {
    fn NSLog(format: *const NSString, ...);
}

pub fn lifecycle(message: &str) {
    let format = NSString::from_str("%@");
    let message = NSString::from_str(&format!("Qiyan: {message}"));
    // SAFETY: the fixed format consumes one live Objective-C NSString pointer.
    unsafe {
        NSLog(&*format, &*message as *const NSString);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lifecycle_logging_treats_percent_signs_as_literal_message_data() {
        super::lifecycle("diagnostic_test 100% %s");
    }
}
