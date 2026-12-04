//! Which GlowKey is running: the build, where it was launched from, and how it
//! is signed. Written once, on the first STARTUP line.
//!
//! All three answer questions the log could not answer before. On 2026-12-04 a
//! report of "Vietnamese sometimes turns itself off" traced back to two
//! different builds taking turns under one bundle identifier: a September
//! build in `/Applications`, signed ad-hoc and started by the login item, and a
//! newer one signed with the stable certificate. macOS keeps one Accessibility
//! grant per bundle identifier, so whichever ran second found the grant made for
//! the other and sat at the permission gate. The only clue in the log was that
//! the KEY lines changed format halfway through. With this line, the same answer
//! is one `rg STARTUP` away.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_foundation::NSBundle;
use objc2_security::{
    kSecCSSigningInformation, kSecCodeInfoCertificates, kSecCodeInfoFlags, SecCSFlags,
    SecCertificate, SecCode, SecStaticCode,
};

/// `kSecCodeSignatureAdhoc`: the signature names a hash of the code, not a
/// certificate, so the Accessibility grant follows the hash and every code change
/// needs a new one.
const SIGNATURE_ADHOC: u32 = 0x0002;

/// One line naming this build: version and commit, bundle path, signature.
///
/// For example `GlowKey 0.1.0 (8b8814d) at /Applications/GlowKey.app, signed by
/// "GlowKey Developer"`.
pub(super) fn describe() -> String {
    let bundle = NSBundle::mainBundle().bundlePath().to_string();
    format!(
        "GlowKey {} at {bundle}, {}",
        crate::about_window::build_string(),
        signature()
    )
}

/// How the running code is signed, in the words the log should use.
fn signature() -> String {
    match signing_information() {
        Some(Signature::Certificate(name)) => format!("signed by \"{name}\""),
        Some(Signature::AdHoc) => {
            "signed ad-hoc (the Accessibility grant will not survive a code change)".to_string()
        }
        Some(Signature::Unsigned) => "unsigned".to_string(),
        None => "signature unreadable".to_string(),
    }
}

enum Signature {
    Certificate(String),
    AdHoc,
    Unsigned,
}

/// Reads the signature of the running process through the Security framework,
/// the same source `codesign -dv` reads. Asked once at startup, never on the
/// keystroke path.
fn signing_information() -> Option<Signature> {
    let mut code: *mut SecCode = std::ptr::null_mut();
    // SAFETY: `code` is a valid out pointer; on success it holds a +1 reference.
    let status = unsafe { SecCode::copy_self(SecCSFlags::DefaultFlags, NonNull::from(&mut code)) };
    if status != 0 {
        return None;
    }
    // SAFETY: a +1 reference returned by a Copy function, released on drop.
    let code = unsafe { CFRetained::from_raw(NonNull::new(code)?) };

    let mut static_code: *const SecStaticCode = std::ptr::null();
    // SAFETY: as above.
    let status =
        unsafe { code.copy_static_code(SecCSFlags::DefaultFlags, NonNull::from(&mut static_code)) };
    if status != 0 {
        return None;
    }
    // SAFETY: as above.
    let static_code = unsafe { CFRetained::from_raw(NonNull::new(static_code.cast_mut())?) };

    let mut info: *const CFDictionary = std::ptr::null();
    // SAFETY: as above.
    let status = unsafe {
        SecCode::copy_signing_information(
            &static_code,
            SecCSFlags(kSecCSSigningInformation),
            NonNull::from(&mut info),
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: as above.
    let info = unsafe { CFRetained::from_raw(NonNull::new(info.cast_mut())?) };

    // SAFETY: the keys are CFStrings the Security framework exports, and the
    // values are borrowed from `info`, which outlives them.
    let flags = unsafe { lookup(&info, kSecCodeInfoFlags) }
        .and_then(|value| value.downcast_ref::<CFNumber>())
        .and_then(CFNumber::as_i64);
    let Some(flags) = flags else {
        // No flags at all is what an unsigned binary reports.
        return Some(Signature::Unsigned);
    };
    if flags as u32 & SIGNATURE_ADHOC != 0 {
        return Some(Signature::AdHoc);
    }

    // SAFETY: as above.
    let leaf = unsafe { lookup(&info, kSecCodeInfoCertificates) }
        .and_then(|value| value.downcast_ref::<CFArray>())
        .filter(|chain| chain.count() > 0)
        // SAFETY: index 0 exists; the element is the leaf `SecCertificateRef`.
        .map(|chain| unsafe { chain.value_at_index(0) })
        .and_then(|leaf| NonNull::new(leaf.cast_mut()));
    let name = leaf
        // SAFETY: borrowed from `info` for the duration of this call.
        .and_then(|leaf| unsafe { leaf.cast::<SecCertificate>().as_ref().subject_summary() })
        .map(|name| name.to_string())
        .unwrap_or_else(|| "an unnamed certificate".to_string());
    Some(Signature::Certificate(name))
}

/// A borrowed value from a CF dictionary.
///
/// # Safety
///
/// The returned reference must not outlive `dict`.
unsafe fn lookup<'a>(dict: &'a CFDictionary, key: &CFString) -> Option<&'a CFType> {
    let key: *const CFString = key;
    // SAFETY: `key` is a valid CFString; the value is retained by `dict`.
    let value = unsafe { dict.value(key.cast::<c_void>()) };
    // SAFETY: a non-null value in a CF dictionary is a CF object.
    unsafe { value.cast::<CFType>().as_ref() }
}
