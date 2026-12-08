//! Blocking transport over nusb: the synchronous [`Device`] API, with no
//! async runtime, on a pure Rust USB stack.
//!
//! Every transfer has a timeout ([`Transport::set_timeout`]); a transfer
//! that runs out of time is cancelled and reported as [`Error::Timeout`].
//! [`Transport::reset_recovery`] runs the Bulk-Only Mass Storage reset
//! recovery, for a device left mid-command by a host that went away.
use std::time::Duration;

use crate::operation::{OperationSteps, UsbStep};
use nusb::{
    DeviceInfo, MaybeFuture,
    transfer::{Buffer, Bulk, ControlOut, ControlType, In, Out, Recipient, TransferError},
};
use thiserror::Error;

/// Timeout of every transfer, unless changed with [`Transport::set_timeout`].
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a cancelled transfer may take to come back.
const CANCEL_GRACE: Duration = Duration::from_secs(2);

/// Bulk-Only Mass Storage Reset, the class request of the Bulk-Only Transport.
const REQUEST_BULK_ONLY_RESET: u8 = 0xff;

/// Error of the blocking nusb transport
#[derive(Debug, Error)]
pub enum Error {
    #[error("USB transfer failed: {0}")]
    Transfer(#[from] TransferError),
    #[error("USB transfer timed out")]
    Timeout,
    #[error("short USB transfer: {actual} of {expected} bytes")]
    Short { expected: usize, actual: usize },
    #[error("USB error: {0}")]
    Usb(#[from] nusb::Error),
}

/// Error indicate a device is not available
#[derive(Debug, Error)]
pub enum DeviceUnavailable {
    #[error("Device is not available: {0}")]
    UsbError(#[from] nusb::Error),
    #[error("Device has no interface with a bulk IN and a bulk OUT endpoint")]
    NotFound,
}

/// List Rockchip devices (vendor id 0x2207).
///
/// This only reads what the operating system cached when the devices
/// enumerated; nothing is sent to them.
pub fn devices() -> std::result::Result<impl Iterator<Item = DeviceInfo>, nusb::Error> {
    Ok(nusb::list_devices()
        .wait()?
        .filter(|d| d.vendor_id() == 0x2207))
}

impl From<Error> for crate::device::Error<Error> {
    fn from(value: Error) -> Self {
        Self::UsbError(value)
    }
}

/// Blocking nusb based Transport for rockusb operation
pub struct Transport {
    interface: nusb::Interface,
    ep_in: nusb::Endpoint<Bulk, In>,
    ep_out: nusb::Endpoint<Bulk, Out>,
    timeout: Duration,
}

impl Transport {
    /// Timeout of every transfer.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Change the timeout of every transfer, e.g. for a long erase.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// The claimed interface.
    pub fn interface(&self) -> &nusb::Interface {
        &self.interface
    }

    /// Bulk-Only Mass Storage reset recovery: the class reset request, then
    /// clear-halt on both bulk endpoints.
    ///
    /// A device a host left in the middle of a command (because it crashed,
    /// was interrupted, or timed out) waits for the rest of that command; this
    /// makes it ready for a new command block instead.
    pub fn reset_recovery(&mut self) -> Result<(), Error> {
        self.interface
            .control_out(
                ControlOut {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request: REQUEST_BULK_ONLY_RESET,
                    value: 0,
                    index: u16::from(self.interface.interface_number()),
                    data: &[],
                },
                self.timeout,
            )
            .wait()?;
        self.ep_in.clear_halt().wait()?;
        self.ep_out.clear_halt().wait()?;
        Ok(())
    }

    fn bulk_out(&mut self, data: &[u8]) -> Result<(), Error> {
        let completion = transfer(&mut self.ep_out, Buffer::from(data.to_vec()), self.timeout)?;
        if completion.actual_len != data.len() {
            return Err(Error::Short {
                expected: data.len(),
                actual: completion.actual_len,
            });
        }
        Ok(())
    }

    fn bulk_in(&mut self, data: &mut [u8]) -> Result<(), Error> {
        // IN transfers must ask for a multiple of the maximum packet size.
        let requested = data.len().next_multiple_of(self.ep_in.max_packet_size());
        let completion = transfer(&mut self.ep_in, Buffer::new(requested), self.timeout)?;
        let got = completion.buffer.len().min(data.len());
        data[..got].copy_from_slice(&completion.buffer[..got]);
        Ok(())
    }
}

/// Run one transfer to completion: cancel it if it outlasts `timeout`.
fn transfer<Dir: nusb::transfer::EndpointDirection>(
    ep: &mut nusb::Endpoint<Bulk, Dir>,
    buf: Buffer,
    timeout: Duration,
) -> Result<nusb::transfer::Completion, Error> {
    ep.submit(buf);
    let completion = match ep.wait_next_complete(timeout) {
        Some(completion) => completion,
        None => {
            ep.cancel_all();
            // Reap the cancelled transfer so the endpoint is idle again.
            let _ = ep.wait_next_complete(CANCEL_GRACE);
            return Err(Error::Timeout);
        }
    };
    completion.status?;
    Ok(completion)
}

impl crate::device::Transport for Transport {
    type TransportError = Error;

    fn handle_operation<O, T>(&mut self, mut operation: O) -> crate::device::DeviceResult<T, Self>
    where
        O: OperationSteps<T>,
    {
        loop {
            match operation.step() {
                UsbStep::WriteBulk { data } => self.bulk_out(data)?,
                UsbStep::ReadBulk { data } => self.bulk_in(data)?,
                UsbStep::WriteControl {
                    request_type,
                    request,
                    value,
                    index,
                    data,
                } => {
                    let control_type = match (request_type >> 5) & 0x03 {
                        1 => ControlType::Class,
                        2 => ControlType::Vendor,
                        _ => ControlType::Standard,
                    };
                    let recipient = match request_type & 0x1f {
                        1 => Recipient::Interface,
                        2 => Recipient::Endpoint,
                        3 => Recipient::Other,
                        _ => Recipient::Device,
                    };
                    self.interface
                        .control_out(
                            ControlOut {
                                control_type,
                                recipient,
                                request,
                                value,
                                index,
                                data,
                            },
                            self.timeout,
                        )
                        .wait()
                        .map_err(Error::from)?;
                }
                UsbStep::Finished(r) => break r.map_err(|e| e.into()),
            }
        }
    }
}

pub type Device = crate::device::Device<Transport>;
impl Device {
    /// Open a device from its device info and claim its rockusb interface.
    pub fn from_usb_device_info(info: &DeviceInfo) -> std::result::Result<Self, DeviceUnavailable> {
        let device = info.open().wait()?;
        Self::from_usb_device(device)
    }

    /// Claim the rockusb interface (the first with a bulk IN and a bulk OUT
    /// endpoint) of an opened device. On Linux a kernel driver bound to it
    /// (usb-storage, after a reset to mass-storage mode) is detached first.
    pub fn from_usb_device(device: nusb::Device) -> std::result::Result<Self, DeviceUnavailable> {
        for config in device.configurations() {
            for iface_setting in config.interface_alt_settings() {
                let output = iface_setting.endpoints().find(|e| {
                    e.direction() == nusb::transfer::Direction::Out
                        && e.transfer_type() == nusb::descriptors::TransferType::Bulk
                });
                let input = iface_setting.endpoints().find(|e| {
                    e.direction() == nusb::transfer::Direction::In
                        && e.transfer_type() == nusb::descriptors::TransferType::Bulk
                });

                if let (Some(input), Some(output)) = (input, output) {
                    let interface = device
                        .detach_and_claim_interface(iface_setting.interface_number())
                        .wait()?;
                    let ep_in = interface.endpoint::<Bulk, In>(input.address())?;
                    let ep_out = interface.endpoint::<Bulk, Out>(output.address())?;
                    return Ok(Device::new(Transport {
                        interface,
                        ep_in,
                        ep_out,
                        timeout: DEFAULT_TIMEOUT,
                    }));
                }
            }
        }
        Err(DeviceUnavailable::NotFound)
    }
}
