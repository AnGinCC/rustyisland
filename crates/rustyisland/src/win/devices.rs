//! Battery levels Windows knows about: Bluetooth mice, keyboards, headsets and controllers report them as a device
//! property. Devices behind a maker's own USB dongle do not report to Windows at all.

use std::time::Duration;

use island_core::devices::collect;
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows_collections::IIterable;
use windows::Foundation::IPropertyValue;
use windows::core::{HSTRING, Interface};

use super::{Event, Tx};

const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const CONNECTED: &str = "{83DA6326-97A6-4088-9453-A1923F573B29} 15";

fn read() -> Option<Vec<(String, u8)>> {
    let wanted: IIterable<HSTRING> = vec![HSTRING::from(BATTERY), HSTRING::from(CONNECTED)].into();
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::new(),
        &wanted,
        DeviceInformationKind::Device,
    )
    .ok()?
    .join()
    .ok()?;
    let mut out = Vec::new();
    for info in all {
        let Ok(props) = info.Properties() else { continue };
        let value = |key: &str| props.Lookup(&HSTRING::from(key)).ok().and_then(|v| v.cast::<IPropertyValue>().ok());
        let Some(percent) = value(BATTERY).and_then(|v| v.GetUInt8().ok()) else { continue };
        if value(CONNECTED).and_then(|v| v.GetBoolean().ok()) == Some(false) {
            continue;
        }
        let Ok(name) = info.Name() else { continue };
        out.push((name.to_string(), percent));
    }
    Some(out)
}

pub fn spawn(tx: Tx) {
    std::thread::spawn(move || {
        super::init_com();
        loop {
            if let Some(found) = read() {
                if tx.send(Event::Devices(collect(found))).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}
