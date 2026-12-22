//! Master volume and mute of the default speakers, with instant Core Audio callback notifications
//! (adapted from rustyfiles' `rf-win/src/sysstatus/audio.rs`).
//! Our own writes carry `OWN_CONTEXT` so dragging the in-island slider never triggers an external OSD flash.

#![allow(non_snake_case)]

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{GUID, PCWSTR, implement};

use super::{Event, Tx};

/// Marks writes originating from our own in-island controls so `OnNotify` ignores their echo.
const OWN_CONTEXT: GUID = GUID::from_u128(0x6d2f_8c41_3a19_4e7b_9b52_1c40_e8a3_71d2);
const BURST: Duration = Duration::from_millis(150);

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

pub fn set(v: f32) {
    unsafe {
        match endpoint() {
            Some(e) => {
                if let Err(err) = e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), &OWN_CONTEXT) {
                    super::log::log(&format!("volume not set: {err}"));
                }
            }
            None => super::log::log("volume not set: no default audio output"),
        }
    }
}

pub fn set_mute(muted: bool) {
    unsafe {
        if let Some(e) = endpoint() {
            let _ = e.SetMute(muted, &OWN_CONTEXT);
        }
    }
}

enum Msg {
    Devices,
    Level { volume: f32, muted: bool },
}

#[implement(IMMNotificationClient)]
struct DeviceEvents {
    tx: Sender<Msg>,
}

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Devices);
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Devices);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Devices);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _id: &PCWSTR) -> windows::core::Result<()> {
        if flow == eRender && role == eConsole {
            let _ = self.tx.send(Msg::Devices);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents {
    tx: Sender<Msg>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, notify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if notify.is_null() {
            return Ok(());
        }
        let d = unsafe { &*notify };
        if d.guidEventContext != OWN_CONTEXT {
            let _ = self.tx.send(Msg::Level {
                volume: d.fMasterVolume.clamp(0.0, 1.0),
                muted: d.bMuted.as_bool(),
            });
        }
        Ok(())
    }
}

struct Attached {
    ep: IAudioEndpointVolume,
    cb: IAudioEndpointVolumeCallback,
}

impl Attached {
    fn open(en: &IMMDeviceEnumerator, tx: &Sender<Msg>) -> Option<Self> {
        unsafe {
            let device = en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            let ep = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()?;
            let cb: IAudioEndpointVolumeCallback = VolumeEvents { tx: tx.clone() }.into();
            let _ = ep.RegisterControlChangeNotify(&cb);
            Some(Self { ep, cb })
        }
    }

    fn level(&self) -> (f32, bool) {
        unsafe {
            let v = self.ep.GetMasterVolumeLevelScalar().unwrap_or(0.5).clamp(0.0, 1.0);
            let m = self.ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            (v, m)
        }
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ep.UnregisterControlChangeNotify(&self.cb);
        }
    }
}

pub fn spawn(tx: EventTx) {
    let _ = std::thread::Builder::new().name("ri-volume".into()).spawn(move || run(tx));
}

type EventTx = Tx;

fn run(out: EventTx) {
    super::init_com();
    let Ok(en) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else {
        super::log::log("volume: no device enumerator, watcher off");
        return;
    };
    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = mpsc::channel();
    let events: IMMNotificationClient = DeviceEvents { tx: tx.clone() }.into();
    let _ = unsafe { en.RegisterEndpointNotificationCallback(&events) };

    let mut attached = Attached::open(&en, &tx);
    if attached.is_none() {
        super::log::log("volume: no default audio endpoint yet, retrying");
    }
    let mut last_level = attached.as_ref().map(|a| a.level());
    if let Some((level, muted)) = last_level {
        if !out.send(Event::Volume { level, muted, external: false }) {
            unsafe { let _ = en.UnregisterEndpointNotificationCallback(&events); }
            return;
        }
    }

    loop {
        // The audio service is not always up when the island starts at sign-in; an unattached
        // watcher would never see a volume change again, so keep retrying until it sticks.
        let msg = if attached.is_some() {
            match rx.recv() {
                Ok(m) => m,
                Err(_) => break,
            }
        } else {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    attached = Attached::open(&en, &tx);
                    if let Some((level, muted)) = attached.as_ref().map(|a| a.level()) {
                        super::log::log("volume: endpoint attached");
                        last_level = Some((level, muted));
                        if !out.send(Event::Volume { level, muted, external: false }) {
                            break;
                        }
                    }
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };
        match msg {
            Msg::Devices => {
                while rx.recv_timeout(BURST).is_ok() {}
                drop(attached.take());
                attached = Attached::open(&en, &tx);
                if let Some((level, muted)) = attached.as_ref().map(|a| a.level()) {
                    super::log::log("volume: endpoint re-attached");
                    last_level = Some((level, muted));
                    if !out.send(Event::Volume { level, muted, external: false }) {
                        break;
                    }
                }
            }
            Msg::Level { volume, muted } => {
                let changed = last_level.is_none_or(|(pv, pm)| (volume - pv).abs() > 0.002 || muted != pm);
                if changed {
                    last_level = Some((volume, muted));
                    if !out.send(Event::Volume { level: volume, muted, external: true }) {
                        break;
                    }
                }
            }
        }
    }
    drop(attached.take());
    unsafe {
        let _ = en.UnregisterEndpointNotificationCallback(&events);
    }
}
