//! Builds a `PROC_THREAD_ATTRIBUTE_LIST` that stays valid until CreateProcess returns.
#![allow(unsafe_code)]

use std::ptr;

use extension_api::GatewayError;

use crate::sidecar_app_container_ffi::{
    DeleteProcThreadAttributeList, GetLastError, InitializeProcThreadAttributeList,
    SecurityCapabilities, SidAndAttributes, UpdateProcThreadAttribute,
};
use crate::sidecar_child_programs::{
    PolicyRequest, CHILD_PROCESS_RESTRICTED, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
};
use crate::sidecar_process_mitigation::{creation_policy, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY};

const PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES: usize = 0x0002_0009;
const PROC_THREAD_ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;
const SE_GROUP_ENABLED: u32 = 0x0000_0004;
/// Security capabilities, the inherited handle list, the mitigation and the child process policy.
const ATTRIBUTE_COUNT: u32 = 4;

/// Heap-backed security, handle list and policies, so pointers stay valid if this struct moves.
pub(crate) struct LaunchAttributes {
    _cap: Box<SidAndAttributes>,
    _security: Box<SecurityCapabilities>,
    _handles: Box<[*mut std::ffi::c_void; 3]>,
    _mitigation: Box<u64>,
    _child_policy: Box<u32>,
    child_programs: PolicyRequest,
    attr_buf: Vec<u8>,
}

impl LaunchAttributes {
    /// `child_stdio`: stdin read, stdout write, stderr write (inheritable child ends).
    pub(crate) unsafe fn new(
        app_sid: *mut std::ffi::c_void,
        cap_sid: *mut std::ffi::c_void,
        child_stdio: [*mut std::ffi::c_void; 3],
    ) -> Result<Self, GatewayError> {
        let mut cap = Box::new(SidAndAttributes {
            sid: cap_sid,
            attributes: SE_GROUP_ENABLED,
        });
        let cap_ptr = cap.as_mut() as *mut SidAndAttributes;
        let mut security = Box::new(SecurityCapabilities {
            app_container_sid: app_sid,
            capabilities: cap_ptr,
            capability_count: 1,
            reserved: 0,
        });
        let mut handles = Box::new(child_stdio);
        let mut attr_buf = attribute_buffer()?;
        add_attribute(AttributeUpdate {
            attr_buf: &mut attr_buf,
            attribute: PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            value: security.as_mut() as *mut SecurityCapabilities as *mut std::ffi::c_void,
            size: std::mem::size_of::<SecurityCapabilities>(),
            label: "UpdateProcThreadAttribute(security)",
        })?;
        add_attribute(AttributeUpdate {
            attr_buf: &mut attr_buf,
            attribute: PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            value: handles.as_mut() as *mut _ as *mut std::ffi::c_void,
            size: std::mem::size_of_val(handles.as_ref()),
            label: "UpdateProcThreadAttribute(handles)",
        })?;
        let mitigation = add_mitigation_policy(&mut attr_buf)?;
        let (child_policy, child_programs) = add_child_process_policy(&mut attr_buf)?;
        Ok(Self {
            _cap: cap,
            _security: security,
            _handles: handles,
            _mitigation: mitigation,
            _child_policy: child_policy,
            child_programs,
            attr_buf,
        })
    }

    pub(crate) fn list_ptr(&mut self) -> *mut std::ffi::c_void {
        self.attr_buf.as_mut_ptr().cast()
    }

    /// Whether this Windows took the wish that the process starts no other programs.
    pub(crate) fn child_programs(&self) -> PolicyRequest {
        self.child_programs
    }
}

impl Drop for LaunchAttributes {
    fn drop(&mut self) {
        if self.attr_buf.is_empty() {
            return;
        }
        // SAFETY: `attr_buf` was initialized by `InitializeProcThreadAttributeList` and has not yet been deleted.
        unsafe {
            DeleteProcThreadAttributeList(self.attr_buf.as_mut_ptr().cast());
        }
        self.attr_buf.clear();
    }
}

struct AttributeUpdate<'a> {
    attr_buf: &'a mut Vec<u8>,
    attribute: usize,
    value: *mut std::ffi::c_void,
    size: usize,
    label: &'a str,
}

unsafe fn attribute_buffer() -> Result<Vec<u8>, GatewayError> {
    let mut attr_size = 0usize;
    InitializeProcThreadAttributeList(ptr::null_mut(), ATTRIBUTE_COUNT, 0, &mut attr_size);
    let mut attr_buf = vec![0u8; attr_size];
    if InitializeProcThreadAttributeList(
        attr_buf.as_mut_ptr().cast(),
        ATTRIBUTE_COUNT,
        0,
        &mut attr_size,
    ) == 0
    {
        return Err(attr_error("InitializeProcThreadAttributeList"));
    }
    Ok(attr_buf)
}

/// Strict handle checks off: Windows turns them on for AppContainer processes, and the JVM cancels
/// blocking socket calls by closing their handles (`sidecar_process_mitigation.rs`). The returned box
/// holds the value the list points to, so it must live as long as the list.
unsafe fn add_mitigation_policy(attr_buf: &mut Vec<u8>) -> Result<Box<u64>, GatewayError> {
    let mut mitigation = Box::new(creation_policy());
    add_attribute(AttributeUpdate {
        attr_buf,
        attribute: PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
        value: mitigation.as_mut() as *mut u64 as *mut std::ffi::c_void,
        size: std::mem::size_of::<u64>(),
        label: "UpdateProcThreadAttribute(mitigation policy)",
    })?;
    Ok(mitigation)
}

/// No other programs for the process (`sidecar_child_programs.rs`). A Windows that does not know the
/// attribute leaves the list as it was. The returned box must live as long as the list, as above.
unsafe fn add_child_process_policy(
    attr_buf: &mut Vec<u8>,
) -> Result<(Box<u32>, PolicyRequest), GatewayError> {
    let mut policy = Box::new(CHILD_PROCESS_RESTRICTED);
    let mut update = AttributeUpdate {
        attr_buf,
        attribute: PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
        value: policy.as_mut() as *mut u32 as *mut std::ffi::c_void,
        size: std::mem::size_of::<u32>(),
        label: "UpdateProcThreadAttribute(child process policy)",
    };
    match PolicyRequest::from_outcome(try_attribute(&mut update)) {
        Ok(request) => Ok((policy, request)),
        Err(code) => Err(give_up(update, code)),
    }
}

unsafe fn add_attribute(mut update: AttributeUpdate<'_>) -> Result<(), GatewayError> {
    try_attribute(&mut update).map_err(|code| give_up(update, code))
}

/// Adds one attribute, or returns the Win32 error with the list as it was before.
unsafe fn try_attribute(update: &mut AttributeUpdate<'_>) -> Result<(), u32> {
    if UpdateProcThreadAttribute(
        update.attr_buf.as_mut_ptr().cast(),
        0,
        update.attribute,
        update.value,
        update.size,
        ptr::null_mut(),
        ptr::null_mut(),
    ) == 0
    {
        return Err(GetLastError());
    }
    Ok(())
}

/// Deletes a list that cannot be finished and names the attribute that failed.
unsafe fn give_up(update: AttributeUpdate<'_>, code: u32) -> GatewayError {
    DeleteProcThreadAttributeList(update.attr_buf.as_mut_ptr().cast());
    update.attr_buf.clear();
    attr_failure(update.label, code)
}

fn attr_error(api: &str) -> GatewayError {
    // SAFETY: `GetLastError` reads the calling thread's last Win32 error code with no side effects.
    attr_failure(api, unsafe { GetLastError() })
}

fn attr_failure(api: &str, code: u32) -> GatewayError {
    GatewayError::Unavailable(format!(
        "cannot start the sidecar inside an AppContainer ({api} failed, Win32 {code})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One past every attribute the Windows headers know, as the child process policy is to an old Windows.
    const ATTRIBUTE_WINDOWS_DOES_NOT_KNOW: usize = 0x0002_FFFF;

    fn update<'a>(
        attr_buf: &'a mut Vec<u8>,
        attribute: usize,
        value: &mut u32,
    ) -> AttributeUpdate<'a> {
        AttributeUpdate {
            attr_buf,
            attribute,
            value: value as *mut u32 as *mut std::ffi::c_void,
            size: std::mem::size_of::<u32>(),
            label: "test",
        }
    }

    #[test]
    fn the_list_of_a_sandboxed_sidecar_asks_for_no_other_programs() {
        // The list only stores the pointers; no process is created with it.
        // SAFETY: all handles and SIDs are null and never used.
        let attributes = unsafe {
            LaunchAttributes::new(ptr::null_mut(), ptr::null_mut(), [ptr::null_mut(); 3])
        }
        .expect("four attributes fit the list");
        assert_eq!(attributes.child_programs(), PolicyRequest::Accepted);
        assert_eq!(*attributes._child_policy, 1);
    }

    #[test]
    fn an_attribute_windows_does_not_know_leaves_the_list_usable() {
        // SAFETY: `list` is a fresh attribute list, and both values outlive it.
        unsafe {
            let mut list = attribute_buffer().expect("list");
            let mut value = 1u32;
            let outcome = try_attribute(&mut update(
                &mut list,
                ATTRIBUTE_WINDOWS_DOES_NOT_KNOW,
                &mut value,
            ));
            assert_eq!(
                PolicyRequest::from_outcome(outcome),
                Ok(PolicyRequest::UnknownToWindows),
                "Windows said {outcome:?}"
            );
            let (_policy, request) = add_child_process_policy(&mut list).expect("still usable");
            assert_eq!(request, PolicyRequest::Accepted);
            DeleteProcThreadAttributeList(list.as_mut_ptr().cast());
        }
    }

    #[test]
    fn a_value_windows_refuses_is_a_failed_start() {
        // SAFETY: as above; a `DWORD` attribute given a size of one byte.
        unsafe {
            let mut list = attribute_buffer().expect("list");
            let mut value = 1u32;
            let mut wrong = update(
                &mut list,
                PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
                &mut value,
            );
            wrong.size = 1;
            let error = add_attribute(wrong).expect_err("a wrong size").to_string();
            assert!(error.contains("test failed"), "{error}");
            assert!(list.is_empty(), "the list is gone");
        }
    }
}
