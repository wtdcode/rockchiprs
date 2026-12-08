mod common;

use anyhow::{Result, anyhow};
use clap::Parser;
use common::{Command, ExampleDevice, Opts};
use rockusb::nusb_blocking::Device;

fn list_available_devices() -> Result<()> {
    let devices = rockusb::nusb_blocking::devices()?;
    println!("Available rockchip devices:");
    for d in devices {
        println!(
            "* Bus {} Device {} ID {:04x}:{:04x}",
            d.bus_id(),
            d.device_address(),
            d.vendor_id(),
            d.product_id()
        );
    }

    Ok(())
}

fn main() -> Result<()> {
    let opt = Opts::parse();

    // Commands that don't talk a device
    if matches!(opt.command, Command::List) {
        return list_available_devices();
    }

    let mut devices = rockusb::nusb_blocking::devices()?;
    let info = if let Some(dev) = opt.device {
        devices
            .find(|d| dev.matches_bus(d.bus_id(), d.device_address()))
            .ok_or_else(|| anyhow!("Specified device not found"))?
    } else {
        let mut devices: Vec<_> = devices.collect();
        match devices.len() {
            0 => Err(anyhow!("No devices found")),
            1 => Ok(devices.pop().unwrap()),
            _ => {
                drop(devices);
                let _ = list_available_devices();
                println!();
                Err(anyhow!(
                    "Please select a specific device using the -d option"
                ))
            }
        }?
    };

    let device = Device::from_usb_device_info(&info)?;
    let device = ExampleDevice::new(device);
    opt.command.run(device)
}
