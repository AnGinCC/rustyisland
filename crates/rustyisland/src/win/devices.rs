//! Battery levels Windows knows about: Bluetooth mice, keyboards, headsets and controllers report them as a device
//! property. Devices behind a maker's own USB dongle do not report to Windows at all.

use std::time::Duration;

use island_core::devices::{Reading, collect};
use windows::Devices::Bluetooth::BluetoothCacheMode;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristicUuids, GattCommunicationStatus, GattDeviceService, GattServiceUuids,
};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows_collections::IIterable;
use windows::Foundation::IPropertyValue;
use windows::Storage::Streams::DataReader;
use windows::core::{HSTRING, Interface};

use super::{Event, Tx};

const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const CONNECTED: &str = "{83DA6326-97A6-4088-9453-A1923F573B29} 15";

/// Every device entry that has a level or a connection state.
fn device_entries() -> windows::core::Result<Vec<Reading>> {
    let wanted: IIterable<HSTRING> = vec![HSTRING::from(BATTERY), HSTRING::from(CONNECTED)].into();
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::new(),
        &wanted,
        DeviceInformationKind::Device,
    )?
    .join()?;
    let mut out = Vec::new();
    for info in all {
        let Ok(props) = info.Properties() else { continue };
        let value = |key: &str| props.Lookup(&HSTRING::from(key)).ok().and_then(|v| v.cast::<IPropertyValue>().ok());
        let battery = value(BATTERY).and_then(|v| v.GetUInt8().ok());
        let connected = value(CONNECTED).and_then(|v| v.GetBoolean().ok());
        if battery.is_none() && connected.is_none() {
            continue;
        }
        let Ok(name) = info.Name() else { continue };
        out.push(Reading { name: name.to_string(), battery, connected });
    }
    Ok(out)
}

/// Low Energy devices (most mice and keyboards) offer the standard Battery Service, and Windows does not always copy
/// its level into the device entry: ask the device. Asked uncached, so one that is not there gives no answer.
fn battery_services() -> windows::core::Result<Vec<Reading>> {
    let selector = GattDeviceService::GetDeviceSelectorFromUuid(GattServiceUuids::Battery()?)?;
    let mut out = Vec::new();
    for info in DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()? {
        let level = || -> windows::core::Result<Option<u8>> {
            let service = GattDeviceService::FromIdAsync(&info.Id()?)?.join()?;
            let found = service.GetCharacteristicsForUuidAsync(GattCharacteristicUuids::BatteryLevel()?)?.join()?;
            for characteristic in found.Characteristics()? {
                let read = characteristic.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
                if read.Status()? == GattCommunicationStatus::Success {
                    return Ok(Some(DataReader::FromBuffer(&read.Value()?)?.ReadByte()?));
                }
            }
            Ok(None)
        };
        if let (Ok(Some(percent)), Ok(name)) = (level(), info.Name()) {
            out.push(Reading { name: name.to_string(), battery: Some(percent), connected: Some(true) });
        }
    }
    Ok(out)
}

pub fn spawn(tx: Tx) {
    std::thread::spawn(move || {
        super::init_com();
        let mut logged = String::new();
        loop {
            let entries = device_entries();
            let services = battery_services();
            // what was found, written once per change, so a missing device can be traced
            let summary = format!(
                "batteries: device entries {}, battery services {}",
                describe(&entries),
                describe(&services)
            );
            if summary != logged {
                super::log::log(&summary);
                logged = summary;
            }
            let found = services.into_iter().chain(entries).flatten();
            if tx.send(Event::Devices(collect(found))).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}

fn describe(read: &windows::core::Result<Vec<Reading>>) -> String {
    match read {
        Ok(list) => {
            let with: Vec<String> =
                list.iter().filter_map(|r| r.battery.map(|b| format!("{} {b}% {:?}", r.name, r.connected))).collect();
            format!("[{}]", with.join(", "))
        }
        Err(e) => format!("failed: {e}"),
    }
}
