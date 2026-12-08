//! Windows qWave (`QOSCreateHandle` / `QOSAddSocketToFlow`) UDP QoS flow management.
//!
//! Works for non-elevated user processes when the Windows `QWAVE` service is available,
//! and degrades gracefully when `QWAVE` is stopped or on non-Windows platforms.

/// Outcome of attempting to attach a bound UDP socket to a qWave QoS flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QosAttachStatus {
    Attached { flow_id: u32 },
    Unavailable(String),
    UnsupportedPlatform,
}

#[cfg(windows)]
mod win_impl {
    use std::net::{SocketAddr, UdpSocket};
    use std::os::windows::io::AsRawSocket;

    use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
    use windows::Win32::NetworkManagement::QoS::{
        QOS_NON_ADAPTIVE_FLOW, QOS_VERSION, QOSAddSocketToFlow, QOSCloseHandle, QOSCreateHandle,
        QOSRemoveSocketFromFlow, QOSTrafficTypeAudioVideo,
    };
    use windows::Win32::Networking::WinSock::{
        ADDRESS_FAMILY, AF_INET, AF_INET6, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, SOCKET,
    };

    use super::QosAttachStatus;

    /// RAII guard owning an open qWave QoS handle and optional socket flow binding.
    pub struct QwaveFlowGuard {
        qos_handle: HANDLE,
        socket: SOCKET,
        flow_id: Option<u32>,
    }

    impl std::fmt::Debug for QwaveFlowGuard {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("QwaveFlowGuard")
                .field("flow_id", &self.flow_id)
                .finish()
        }
    }

    impl Drop for QwaveFlowGuard {
        fn drop(&mut self) {
            if let Some(flow_id) = self.flow_id.take() {
                // SAFETY: `qos_handle`, `socket`, and `flow_id` were returned by `QOSAddSocketToFlow`.
                let _ =
                    unsafe { QOSRemoveSocketFromFlow(self.qos_handle, self.socket, flow_id, 0) };
            }
            if !self.qos_handle.is_invalid() {
                // SAFETY: `qos_handle` was created by `QOSCreateHandle`.
                let ok = unsafe { QOSCloseHandle(self.qos_handle) };
                if !ok.as_bool() {
                    let _ = unsafe { CloseHandle(self.qos_handle) };
                }
            }
        }
    }

    /// Attaches a bound `UdpSocket` to a Windows qWave `AudioVideo` flow (`PLAN.md §2.2`).
    ///
    /// Note: The `UdpSocket` must already be bound via `bind()` before calling this function.
    pub fn attach_qwave_flow(
        socket: &UdpSocket,
        dest_addr: Option<SocketAddr>,
    ) -> (QosAttachStatus, Option<QwaveFlowGuard>) {
        let version = QOS_VERSION {
            MajorVersion: 1,
            MinorVersion: 0,
        };
        let mut qos_handle = HANDLE::default();
        // SAFETY: `version` is initialized and `qos_handle` receives the qWave handle.
        let created = unsafe { QOSCreateHandle(&version, &mut qos_handle) };
        if !created.as_bool() || qos_handle.is_invalid() {
            // SAFETY: Reading Win32 error code immediately after failed `QOSCreateHandle`.
            let err = unsafe { GetLastError() };
            return (
                QosAttachStatus::Unavailable(format!(
                    "QOSCreateHandle failed (code {:#010x}; QWAVE service may be stopped)",
                    err.0
                )),
                None,
            );
        }

        let raw_sock = SOCKET(socket.as_raw_socket() as usize);
        let mut guard = QwaveFlowGuard {
            qos_handle,
            socket: raw_sock,
            flow_id: None,
        };

        let mut flow_id: u32 = 0;
        let attached = match dest_addr {
            Some(SocketAddr::V4(v4)) => {
                let mut sa = SOCKADDR_IN {
                    sin_family: ADDRESS_FAMILY(AF_INET.0),
                    sin_port: v4.port().to_be(),
                    ..Default::default()
                };
                sa.sin_addr.S_un.S_addr = u32::from_ne_bytes(v4.ip().octets());
                // SAFETY: `sa` is a valid `SOCKADDR_IN` pointer cast to `*const SOCKADDR`.
                unsafe {
                    QOSAddSocketToFlow(
                        guard.qos_handle,
                        raw_sock,
                        Some((&raw const sa).cast::<SOCKADDR>()),
                        QOSTrafficTypeAudioVideo,
                        QOS_NON_ADAPTIVE_FLOW,
                        &mut flow_id,
                    )
                }
            }
            Some(SocketAddr::V6(v6)) => {
                let mut sa = SOCKADDR_IN6 {
                    sin6_family: ADDRESS_FAMILY(AF_INET6.0),
                    sin6_port: v6.port().to_be(),
                    ..Default::default()
                };
                sa.sin6_addr.u.Byte = v6.ip().octets();
                sa.Anonymous.sin6_scope_id = v6.scope_id();
                // SAFETY: `sa` is a valid `SOCKADDR_IN6` pointer cast to `*const SOCKADDR`.
                unsafe {
                    QOSAddSocketToFlow(
                        guard.qos_handle,
                        raw_sock,
                        Some((&raw const sa).cast::<SOCKADDR>()),
                        QOSTrafficTypeAudioVideo,
                        QOS_NON_ADAPTIVE_FLOW,
                        &mut flow_id,
                    )
                }
            }
            None => {
                // SAFETY: `destaddr` may be `None` if socket is already `connect()`ed.
                unsafe {
                    QOSAddSocketToFlow(
                        guard.qos_handle,
                        raw_sock,
                        None,
                        QOSTrafficTypeAudioVideo,
                        QOS_NON_ADAPTIVE_FLOW,
                        &mut flow_id,
                    )
                }
            }
        };

        if !attached.as_bool() {
            // SAFETY: Reading Win32 error code immediately after failed `QOSAddSocketToFlow`.
            let err = unsafe { GetLastError() };
            return (
                QosAttachStatus::Unavailable(format!(
                    "QOSAddSocketToFlow failed (code {:#010x})",
                    err.0
                )),
                Some(guard),
            );
        }

        guard.flow_id = Some(flow_id);
        (QosAttachStatus::Attached { flow_id }, Some(guard))
    }
}

#[cfg(not(windows))]
mod win_impl {
    use std::net::{SocketAddr, UdpSocket};

    use super::QosAttachStatus;

    #[derive(Debug)]
    pub struct QwaveFlowGuard;

    pub fn attach_qwave_flow(
        _socket: &UdpSocket,
        _dest_addr: Option<SocketAddr>,
    ) -> (QosAttachStatus, Option<QwaveFlowGuard>) {
        (QosAttachStatus::UnsupportedPlatform, None)
    }
}

pub use win_impl::{QwaveFlowGuard, attach_qwave_flow};
