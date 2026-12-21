//! Shared memory layout (`Local\WarpStationPad_<slot>`) between `warp-stream` (64-bit host)
//! and `warp-xinput-shim` (64-bit or 32-bit game process).

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering, fence};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};

use crate::abi::XinputGamepad;

/// Magic signature `"WPAD"` (`0x57504144`).
pub const SHM_MAGIC: u32 = 0x5750_4144;
/// Shared memory ABI version.
pub const SHM_VERSION: u32 = 1;
/// Maximum XInput slots (`0..4`).
pub const MAX_XINPUT_SLOTS: u32 = 4;

/// Fixed-size atomic shared memory block identical on both `x86` and `x64`.
#[repr(C)]
pub struct SharedGamepadMemory {
    pub magic: u32,
    pub version: u32,
    pub connected: AtomicU32,
    pub seq: AtomicU32,
    pub packet_number: AtomicU32,
    pub buttons: AtomicU32,
    pub triggers: AtomicU32,
    pub thumb_l: AtomicU32,
    pub thumb_r: AtomicU32,
    pub rumble_seq: AtomicU32,
    pub rumble_motors: AtomicU32,
}

/// Snapshot of gamepad inputs written by Host -> read by DLL shim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SharedPadInput {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

impl From<SharedPadInput> for XinputGamepad {
    fn from(v: SharedPadInput) -> Self {
        Self {
            w_buttons: v.buttons,
            b_left_trigger: v.left_trigger,
            b_right_trigger: v.right_trigger,
            s_thumb_lx: v.thumb_lx,
            s_thumb_ly: v.thumb_ly,
            s_thumb_rx: v.thumb_rx,
            s_thumb_ry: v.thumb_ry,
        }
    }
}

/// Returns the Named Shared Memory object name for `slot` (`0..4`).
#[must_use]
pub fn shm_name_for_slot(slot: u32) -> String {
    format!("Local\\WarpStationPad_{slot}")
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Host-side Named Shared Memory owner (`CreateFileMappingW` + `MapViewOfFile`).
pub struct SharedPadHost {
    handle: HANDLE,
    view: NonNull<SharedGamepadMemory>,
    last_rumble_seq: u32,
}

// SAFETY: `SharedGamepadMemory` uses atomic fields (`AtomicU32`) and `handle`/`view` are owned uniquely.
unsafe impl Send for SharedPadHost {}

impl SharedPadHost {
    /// Creates or opens `Local\WarpStationPad_<slot>` and initializes its header.
    pub fn create(slot: u32) -> Result<Self, u32> {
        if slot >= MAX_XINPUT_SLOTS {
            return Err(87); // ERROR_INVALID_PARAMETER
        }
        Self::create_named(&shm_name_for_slot(slot))
    }

    fn create_named(name: &str) -> Result<Self, u32> {
        let name_w = to_wide(name);
        // SAFETY: Creating a pagefile-backed named shared memory block sized for `SharedGamepadMemory`.
        let handle = unsafe {
            CreateFileMappingW(
                windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                0,
                size_of::<SharedGamepadMemory>() as u32,
                name_w.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(unsafe { GetLastError() });
        }
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

        // SAFETY: Mapping full `SharedGamepadMemory` region with R/W access.
        let mapped = unsafe {
            MapViewOfFile(
                handle,
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                size_of::<SharedGamepadMemory>(),
            )
        };
        let Some(view) = NonNull::new(mapped.Value.cast::<SharedGamepadMemory>()) else {
            let err = unsafe { GetLastError() };
            unsafe { CloseHandle(handle) };
            return Err(err);
        };

        // SAFETY: `view` points to writable mapped memory of `size_of::<SharedGamepadMemory>()`.
        // Fresh pagefile-backed mappings are OS-zeroed; when reopening an existing mapping we
        // avoid `write_bytes` over live atomics and update fields atomically.
        unsafe {
            let mem = view.as_ptr();
            if !already_exists {
                std::ptr::addr_of_mut!((*mem).magic).write(SHM_MAGIC);
                std::ptr::addr_of_mut!((*mem).version).write(SHM_VERSION);
                (*mem).seq.store(0, Ordering::Relaxed);
                (*mem).packet_number.store(0, Ordering::Relaxed);
                (*mem).buttons.store(0, Ordering::Relaxed);
                (*mem).triggers.store(0, Ordering::Relaxed);
                (*mem).thumb_l.store(0, Ordering::Relaxed);
                (*mem).thumb_r.store(0, Ordering::Relaxed);
                (*mem).rumble_seq.store(0, Ordering::Relaxed);
                (*mem).rumble_motors.store(0, Ordering::Relaxed);
            } else {
                if std::ptr::addr_of!((*mem).magic).read() != SHM_MAGIC {
                    std::ptr::addr_of_mut!((*mem).magic).write(SHM_MAGIC);
                }
                if std::ptr::addr_of!((*mem).version).read() != SHM_VERSION {
                    std::ptr::addr_of_mut!((*mem).version).write(SHM_VERSION);
                }
                // Reset any odd seqlock left by a crashed writer.
                let cur_seq = (*mem).seq.load(Ordering::Relaxed);
                if cur_seq & 1 != 0 {
                    (*mem).seq.store(cur_seq.wrapping_add(1), Ordering::Release);
                }
            }
            (*mem).connected.store(1, Ordering::Release);
        }

        Ok(Self {
            handle,
            view,
            last_rumble_seq: 0,
        })
    }

    fn mem(&self) -> &SharedGamepadMemory {
        // SAFETY: `self.view` remains mapped and valid for the lifetime of `self`.
        unsafe { self.view.as_ref() }
    }

    /// Marks the virtual controller connected (`true`) or disconnected/passthrough (`false`).
    pub fn set_connected(&self, connected: bool) {
        self.mem()
            .connected
            .store(u32::from(connected), Ordering::Release);
        self.mem().packet_number.fetch_add(1, Ordering::AcqRel);
    }

    /// Publishes fresh gamepad axes, triggers, and buttons lock-free.
    pub fn write_input(&self, input: SharedPadInput) {
        let mem = self.mem();
        let trig = u32::from(input.left_trigger) | (u32::from(input.right_trigger) << 8);
        let tl = u32::from(input.thumb_lx as u16) | (u32::from(input.thumb_ly as u16) << 16);
        let tr = u32::from(input.thumb_rx as u16) | (u32::from(input.thumb_ry as u16) << 16);

        let cur_seq = mem.seq.load(Ordering::Relaxed);
        let odd_seq = if cur_seq & 1 == 0 {
            cur_seq.wrapping_add(1)
        } else {
            cur_seq
        };
        mem.seq.store(odd_seq, Ordering::Release);
        fence(Ordering::Release);
        mem.buttons
            .store(u32::from(input.buttons), Ordering::Relaxed);
        mem.triggers.store(trig, Ordering::Relaxed);
        mem.thumb_l.store(tl, Ordering::Relaxed);
        mem.thumb_r.store(tr, Ordering::Relaxed);
        mem.packet_number.fetch_add(1, Ordering::Relaxed);
        mem.connected.store(1, Ordering::Release);
        fence(Ordering::Release);
        mem.seq.store(odd_seq.wrapping_add(1), Ordering::Release);
    }

    /// Polls if the game wrote a new vibration (`XInputSetState`) command, returning `(low_freq, high_freq)`.
    pub fn poll_rumble(&mut self) -> Option<(u16, u16)> {
        let mem = self.mem();
        let cur_seq = mem.rumble_seq.load(Ordering::Acquire);
        if cur_seq == self.last_rumble_seq {
            return None;
        }
        let motors = mem.rumble_motors.load(Ordering::Acquire);
        self.last_rumble_seq = cur_seq;
        let low = (motors & 0xFFFF) as u16;
        let high = ((motors >> 16) & 0xFFFF) as u16;
        Some((low, high))
    }
}

impl Drop for SharedPadHost {
    fn drop(&mut self) {
        self.mem().connected.store(0, Ordering::Release);
        // SAFETY: `self.view` and `self.handle` were created by `MapViewOfFile` / `CreateFileMappingW`.
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.view.as_ptr().cast::<c_void>(),
            });
            let _ = CloseHandle(self.handle);
        }
    }
}

/// DLL-side lightweight reader/rumble-writer mapped into the game process.
pub struct SharedPadClient {
    handle: HANDLE,
    view: NonNull<SharedGamepadMemory>,
}

// SAFETY: `SharedGamepadMemory` uses lock-free atomics across processes.
unsafe impl Send for SharedPadClient {}
unsafe impl Sync for SharedPadClient {}

impl SharedPadClient {
    /// Opens an existing `Local\WarpStationPad_<slot>` shared memory region created by the host.
    #[must_use]
    pub fn open(slot: u32) -> Option<Self> {
        if slot >= MAX_XINPUT_SLOTS {
            return None;
        }
        Self::open_named(&shm_name_for_slot(slot))
    }

    fn open_named(name: &str) -> Option<Self> {
        let name_w = to_wide(name);
        // SAFETY: Opening existing named shared memory block if the host session is active.
        let handle =
            unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, name_w.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: Mapping the opened region.
        let mapped = unsafe {
            MapViewOfFile(
                handle,
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                size_of::<SharedGamepadMemory>(),
            )
        };
        let Some(view) = NonNull::new(mapped.Value.cast::<SharedGamepadMemory>()) else {
            unsafe { CloseHandle(handle) };
            return None;
        };
        // SAFETY: Validating magic and ABI version before reading fields.
        let valid = unsafe {
            let mem = view.as_ref();
            mem.magic == SHM_MAGIC && mem.version == SHM_VERSION
        };
        if !valid {
            unsafe {
                let _ = UnmapViewOfFile(mapped);
                let _ = CloseHandle(handle);
            }
            return None;
        }
        Some(Self { handle, view })
    }

    fn mem(&self) -> &SharedGamepadMemory {
        // SAFETY: `self.view` is valid for the lifetime of `self`.
        unsafe { self.view.as_ref() }
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.mem().connected.load(Ordering::Acquire) != 0
    }

    #[must_use]
    pub fn read_state(&self) -> Option<(u32, SharedPadInput)> {
        let mem = self.mem();
        if mem.connected.load(Ordering::Acquire) == 0 {
            return None;
        }
        for _ in 0..8 {
            let seq1 = mem.seq.load(Ordering::Acquire);
            if seq1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let packet_number = mem.packet_number.load(Ordering::Relaxed);
            let buttons = (mem.buttons.load(Ordering::Relaxed) & 0xFFFF) as u16;
            let trig = mem.triggers.load(Ordering::Relaxed);
            let tl = mem.thumb_l.load(Ordering::Relaxed);
            let tr = mem.thumb_r.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            let seq2 = mem.seq.load(Ordering::Relaxed);
            if seq1 == seq2 {
                if mem.connected.load(Ordering::Acquire) == 0 {
                    return None;
                }
                return Some((
                    packet_number,
                    SharedPadInput {
                        buttons,
                        left_trigger: (trig & 0xFF) as u8,
                        right_trigger: ((trig >> 8) & 0xFF) as u8,
                        thumb_lx: (tl & 0xFFFF) as u16 as i16,
                        thumb_ly: ((tl >> 16) & 0xFFFF) as u16 as i16,
                        thumb_rx: (tr & 0xFFFF) as u16 as i16,
                        thumb_ry: ((tr >> 16) & 0xFFFF) as u16 as i16,
                    },
                ));
            }
            std::hint::spin_loop();
        }
        None
    }

    pub fn write_rumble(&self, low_freq: u16, high_freq: u16) {
        let mem = self.mem();
        let packed = u32::from(low_freq) | (u32::from(high_freq) << 16);
        mem.rumble_motors.store(packed, Ordering::Relaxed);
        mem.rumble_seq.fetch_add(1, Ordering::Release);
    }
}

impl Drop for SharedPadClient {
    fn drop(&mut self) {
        // SAFETY: `self.view` and `self.handle` were opened by `OpenFileMappingW` / `MapViewOfFile`.
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.view.as_ptr().cast::<c_void>(),
            });
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_memory_pad_roundtrips_state_and_rumble() {
        let test_name = format!("Local\\WarpStationPad_Test_{}", std::process::id());
        let mut host = SharedPadHost::create_named(&test_name).expect("create shm host");
        let client = SharedPadClient::open_named(&test_name).expect("open shm client");
        assert!(client.is_connected());

        host.write_input(SharedPadInput {
            buttons: 0x1400, // A + Guide
            left_trigger: 120,
            right_trigger: 255,
            thumb_lx: -12345,
            thumb_ly: 23456,
            thumb_rx: 512,
            thumb_ry: -1024,
        });

        let (pkt_num, st) = client.read_state().expect("read state");
        assert!(pkt_num >= 1);
        assert_eq!(st.buttons, 0x1400);
        assert_eq!(st.left_trigger, 120);
        assert_eq!(st.right_trigger, 255);
        assert_eq!(st.thumb_lx, -12345);
        assert_eq!(st.thumb_ly, 23456);

        client.write_rumble(0x8000, 0x4000);
        assert_eq!(host.poll_rumble(), Some((0x8000, 0x4000)));
        assert_eq!(host.poll_rumble(), None);

        drop(host);
        assert!(!client.is_connected());
    }
}
