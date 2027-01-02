//! The output Windows sends everyone's sound to.

use wasapi::{Device, DeviceEnumerator, Direction};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::CLSCTX_ALL as ANY_CONTEXT;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

pub fn default_output_id(enumerator: &DeviceEnumerator) -> Option<String> {
    enumerator
        .get_default_device(Direction::Render)
        .and_then(|device| device.get_id())
        .ok()
}

/// Windows has no documented call for this. `IPolicyConfig` is what its own sound panel
/// and FxSound use; the interface has not changed since Windows 7.
/// Calls keep their own device: only the console and multimedia roles move.
pub fn set_default_output(device_id: &str) -> Result<(), String> {
    const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    const RELEASE: usize = 2;
    const SET_DEFAULT_ENDPOINT: usize = 13;
    type Method = *const core::ffi::c_void;
    type Release = unsafe extern "system" fn(*mut core::ffi::c_void) -> u32;
    type SetDefaultEndpoint =
        unsafe extern "system" fn(*mut core::ffi::c_void, *const u16, i32) -> HRESULT;

    let id: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
    let mut policy = std::ptr::null_mut();
    // SAFETY: COM is initialized on this thread, the object is used only when creation
    // succeeded and released once, and the slots are those of `audiopassthru/include/PolicyConfig.h`.
    let results = unsafe {
        let created = CoCreateInstance(
            &POLICY_CONFIG_CLIENT,
            std::ptr::null_mut(),
            CLSCTX_ALL,
            &POLICY_CONFIG,
            &mut policy,
        );
        if created < 0 || policy.is_null() {
            return Err(format!("{created:#010x}"));
        }
        let methods = *policy.cast::<*const Method>();
        let set: SetDefaultEndpoint = std::mem::transmute(*methods.add(SET_DEFAULT_ENDPOINT));
        let release: Release = std::mem::transmute(*methods.add(RELEASE));
        // eConsole and eMultimedia.
        let results = [0, 1].map(|role| set(policy, id.as_ptr(), role));
        release(policy);
        results
    };
    match results.into_iter().find(|result| *result < 0) {
        Some(error) => Err(format!("{error:#010x}")),
        None => Ok(()),
    }
}

/// Loudness (0.0..=1.0) and mute switch of one output.
type Volume = (f32, bool);

/// The volume keys act on the default output, FxSound Speakers, and not on the one that plays.
/// This carries their volume to the real output, and back, as FxSound does.
pub struct VolumeLink {
    ends: [IAudioEndpointVolume; 2],
    seen: [Volume; 2],
}

impl VolumeLink {
    /// Both start from what the user was hearing.
    pub fn new(virtual_output: &Device, real_output: &Device) -> windows::core::Result<Self> {
        let open = |device: &Device| -> windows::core::Result<IAudioEndpointVolume> {
            // SAFETY: COM is initialized on this thread and the interface belongs to the device.
            unsafe { device.as_immdevice().Activate(ANY_CONTEXT, None) }
        };
        let ends = [open(virtual_output)?, open(real_output)?];
        let real = read(&ends[1])?;
        let seen = [write(&ends[0], real)?, real];
        Ok(Self { ends, seen })
    }

    /// Copy the side that moved to the other one. Each side is compared with its own last
    /// value, because a device with coarse steps never repeats the exact number it is given.
    pub fn sync(&mut self) -> windows::core::Result<()> {
        for (from, to) in [(0, 1), (1, 0)] {
            let now = read(&self.ends[from])?;
            if now != self.seen[from] {
                self.seen[from] = now;
                self.seen[to] = write(&self.ends[to], now)?;
                break;
            }
        }
        Ok(())
    }
}

fn read(end: &IAudioEndpointVolume) -> windows::core::Result<Volume> {
    // SAFETY: plain getters on a live interface.
    unsafe { Ok((end.GetMasterVolumeLevelScalar()?, end.GetMute()?.as_bool())) }
}

/// Returns what the device made of it.
fn write(end: &IAudioEndpointVolume, (level, muted): Volume) -> windows::core::Result<Volume> {
    // SAFETY: plain setters on a live interface; a null context is allowed.
    unsafe {
        end.SetMasterVolumeLevelScalar(level, std::ptr::null())?;
        // Last: some drivers clear the mute switch when the level changes.
        end.SetMute(muted, std::ptr::null())?;
    }
    read(end)
}
