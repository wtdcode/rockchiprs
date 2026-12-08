# Rockchip usb protocol host implementation

Rockchip bootroms and early loaders implement an USB protocol to help loader
early firmware, flashing persistant storage etc. This crate contains a sans-io
implementation of that protocol as well as an optional implementations of IO
using libusb or nusb (async, or blocking with the `nusb-blocking` feature).

Printing chip info using libusb backend:
```rust,no_run
# #[cfg(feature = "libusb")] {
# fn main() -> anyhow::Result<()> {
let devices = rockusb::libusb::Devices::new()?;
let mut device = devices.iter().next()
    .ok_or_else(|| anyhow::anyhow!("No Device found"))??;
println!("Chip Info: {:0x?}", device.chip_info()?);
Ok(())
# }
# }
```

Printing chip info using nusb backend:
```rust,no_run
# #[cfg(feature = "nusb")] {
# #[tokio::main]
# async fn main() -> anyhow::Result<()> {
let mut devices = rockusb::nusb::devices().await?;
let info = devices.next()
    .ok_or_else(|| anyhow::anyhow!("No Device found"))?;
let mut device = rockusb::nusb::Device::from_usb_device_info(info).await?;
println!("Chip Info: {:0x?}", device.chip_info().await?);
Ok(())
# }
# }
```

Printing chip info using the blocking nusb backend:
```rust,no_run
# #[cfg(feature = "nusb-blocking")] {
# fn main() -> anyhow::Result<()> {
let info = rockusb::nusb_blocking::devices()?.next()
    .ok_or_else(|| anyhow::anyhow!("No Device found"))?;
let mut device = rockusb::nusb_blocking::Device::from_usb_device_info(&info)?;
println!("Chip Info: {:0x?}", device.chip_info()?);
Ok(())
# }
# }
```

Commands the crate does not model, such as vendor extensions, run through
`CommandBlock::custom`:
```rust,no_run
# #[cfg(feature = "nusb-blocking")] {
# fn main() -> anyhow::Result<()> {
use rockusb::protocol::CommandBlock;
# let info = rockusb::nusb_blocking::devices()?.next().unwrap();
# let mut device = rockusb::nusb_blocking::Device::from_usb_device_info(&info)?;
let mut reply = [0u8; 16];
device.custom_read(CommandBlock::custom(0xc2), &mut reply)?;
# Ok(())
# }
# }
```
