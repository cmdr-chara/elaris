//! Uniform type identifiers for the MIME patterns in a dialog's filters. `NSSavePanel` and
//! `NSOpenPanel` take them beside file extensions and accept every type that conforms to one.
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;

/// The identifier for a lowercase MIME type or range, or `None` when macOS doesn't know it.
#[allow(unsafe_code)]
pub(super) fn type_identifier(mime: &str) -> Option<String> {
    // `UTType` answers a range with a made-up type that no file has.
    match mime {
        "audio/*" => return Some("public.audio".into()),
        "image/*" => return Some("public.image".into()),
        "text/*" => return Some("public.text".into()),
        "video/*" => return Some("public.movie".into()),
        _ => {}
    }
    let class = AnyClass::get(c"UTType")?;
    // SAFETY: `+typeWithMIMEType:` takes an NSString and returns a nullable autoreleased `UTType`,
    // whose `isDynamic` is a BOOL and whose `identifier` is a non-null NSString.
    unsafe {
        let mime = NSString::from_str(mime);
        let ty: Option<Retained<AnyObject>> = objc2::msg_send![class, typeWithMIMEType: &*mime];
        let ty = ty?;
        let dynamic: bool = objc2::msg_send![&*ty, isDynamic];
        if dynamic {
            return None;
        }
        let identifier: Retained<NSString> = objc2::msg_send![&*ty, identifier];
        Some(identifier.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::filter::panel_types;
    use super::type_identifier;

    #[test]
    fn mime_patterns_become_the_types_the_panel_understands() {
        for (mime, identifier) in [
            ("image/*", "public.image"),
            ("video/*", "public.movie"),
            ("image/png", "public.png"),
            ("application/pdf", "com.adobe.pdf"),
        ] {
            assert_eq!(type_identifier(mime).as_deref(), Some(identifier), "{mime}");
        }
        assert_eq!(type_identifier("application/x-made-up"), None);
        assert_eq!(type_identifier("font/*"), None);
    }

    #[test]
    fn a_page_that_takes_photos_and_documents_offers_both() {
        let filters = [("Accepted files".to_owned(), ["docx", "image/*"].map(str::to_owned).to_vec())];
        assert_eq!(panel_types(&filters, type_identifier), ["docx", "public.image"]);
    }
}
