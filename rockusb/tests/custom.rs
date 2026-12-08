use std::collections::BTreeMap;

use rockusb::device::Error;
use rockusb::operation::UsbOperationError;
use rockusb::protocol::{CommandBlock, CommandCode};
use rockusb_mock::{MockDevice, MockDeviceConfig};

fn mock_with_reply(code: u8, reply: &[u8]) -> MockDevice {
    MockDevice::new(MockDeviceConfig {
        custom_replies: BTreeMap::from([(code, reply.to_vec())]),
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn custom_read() {
    let state: Vec<u8> = (0..16).collect();
    let mut mock = mock_with_reply(0xc2, &state);

    let mut reply = [0u8; 16];
    let got = mock
        .device()
        .custom_read(CommandBlock::custom(0xc2), &mut reply)
        .unwrap();
    assert_eq!(got, 16);
    assert_eq!(&reply[..], &state[..]);

    let [(cb, data)] = mock.custom_commands() else {
        panic!("expected one custom command");
    };
    assert_eq!(cb.cd_code(), CommandCode::Other(0xc2));
    assert_eq!(cb.transfer_length(), 16);
    assert!(data.is_empty());
}

#[test]
fn custom_write_then_read() {
    let mut mock = mock_with_reply(0xc1, &[0xa5; 32]);
    let device = mock.device();

    let block = [0x3cu8; 32];
    let sent = device
        .custom_write(CommandBlock::custom(0xc0).with_opcode(1), &block)
        .unwrap();
    assert_eq!(sent, 32);
    let mut answer = [0u8; 32];
    device
        .custom_read(CommandBlock::custom(0xc1), &mut answer)
        .unwrap();
    assert_eq!(answer, [0xa5; 32]);

    let commands = mock.custom_commands();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].0.cd_code(), CommandCode::Other(0xc0));
    assert_eq!(commands[0].0.cd_opcode(), 1);
    assert_eq!(commands[0].1, block);
    assert_eq!(commands[1].0.cd_code(), CommandCode::Other(0xc1));
}

#[test]
fn custom_without_data() {
    let mut mock = MockDevice::default();
    mock.device()
        .custom(CommandBlock::custom(0xd0).with_address(7).with_length(9))
        .unwrap();
    let [(cb, data)] = mock.custom_commands() else {
        panic!("expected one custom command");
    };
    assert_eq!(cb.cd_code(), CommandCode::Other(0xd0));
    assert_eq!((cb.cd_address(), cb.cd_length()), (7, 9));
    assert_eq!(cb.transfer_length(), 0);
    assert!(data.is_empty());
}

#[test]
fn unanswered_custom_read_fails() {
    let mut mock = MockDevice::default();
    let mut reply = [0u8; 8];
    let err = mock
        .device()
        .custom_read(CommandBlock::custom(0xc9), &mut reply)
        .unwrap_err();
    assert!(matches!(
        err,
        Error::OperationError(UsbOperationError::FailedStatus)
    ));
}
