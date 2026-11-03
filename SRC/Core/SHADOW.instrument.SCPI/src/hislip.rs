// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.

//! High-Speed LAN Instrument Protocol (HiSLIP) header parsing and framing.
//!
//! Complies with IVI-6.1: High-Speed LAN Instrument Protocol (HiSLIP).

use serde::{Deserialize, Serialize};

pub const HISLIP_PROLOGUE: [u8; 2] = [0x48, 0x53]; // ASCII "HS"
pub const HISLIP_HEADER_LEN: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum HiSlipMessageType {
    Initialize = 0,
    InitializeResponse = 1,
    FatalError = 2,
    Error = 3,
    AsyncLock = 4,
    AsyncLockResponse = 5,
    Data = 6,
    DataEnd = 7,
    DeviceClearComplete = 8,
    DeviceClearAcknowledge = 9,
    AsyncGrow = 10,
    AsyncGrowResponse = 11,
    AsyncPing = 12,
    AsyncPingResponse = 13,
    AsyncDeviceClear = 14,
    AsyncStatusQuery = 15,
    AsyncStatusResponse = 16,
    AsyncDeviceRemoteLocalControl = 17,
    AsyncDeviceRemoteLocalResponse = 18,
    Unknown(u8),
}

impl From<u8> for HiSlipMessageType {
    fn from(val: u8) -> Self {
        match val {
            0 => Self::Initialize,
            1 => Self::InitializeResponse,
            2 => Self::FatalError,
            3 => Self::Error,
            4 => Self::AsyncLock,
            5 => Self::AsyncLockResponse,
            6 => Self::Data,
            7 => Self::DataEnd,
            8 => Self::DeviceClearComplete,
            9 => Self::DeviceClearAcknowledge,
            10 => Self::AsyncGrow,
            11 => Self::AsyncGrowResponse,
            12 => Self::AsyncPing,
            13 => Self::AsyncPingResponse,
            14 => Self::AsyncDeviceClear,
            15 => Self::AsyncStatusQuery,
            16 => Self::AsyncStatusResponse,
            17 => Self::AsyncDeviceRemoteLocalControl,
            18 => Self::AsyncDeviceRemoteLocalResponse,
            other => Self::Unknown(other),
        }
    }
}

impl HiSlipMessageType {
    pub fn to_u8(&self) -> u8 {
        match self {
            Self::Initialize => 0,
            Self::InitializeResponse => 1,
            Self::FatalError => 2,
            Self::Error => 3,
            Self::AsyncLock => 4,
            Self::AsyncLockResponse => 5,
            Self::Data => 6,
            Self::DataEnd => 7,
            Self::DeviceClearComplete => 8,
            Self::DeviceClearAcknowledge => 9,
            Self::AsyncGrow => 10,
            Self::AsyncGrowResponse => 11,
            Self::AsyncPing => 12,
            Self::AsyncPingResponse => 13,
            Self::AsyncDeviceClear => 14,
            Self::AsyncStatusQuery => 15,
            Self::AsyncStatusResponse => 16,
            Self::AsyncDeviceRemoteLocalControl => 17,
            Self::AsyncDeviceRemoteLocalResponse => 18,
            Self::Unknown(val) => *val,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HiSlipHeader {
    pub message_type: HiSlipMessageType,
    pub control_code: u8,
    pub parameter: u32,
    pub payload_length: u64,
}

impl HiSlipHeader {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < HISLIP_HEADER_LEN {
            return Err(format!(
                "HiSLIP buffer too short: need {} bytes, got {}",
                HISLIP_HEADER_LEN,
                bytes.len()
            ));
        }
        if bytes[0..2] != HISLIP_PROLOGUE {
            return Err(format!(
                "Invalid HiSLIP prologue: expected [0x48, 0x53], got [0x{:02x}, 0x{:02x}]",
                bytes[0], bytes[1]
            ));
        }

        let message_type = HiSlipMessageType::from(bytes[2]);
        let control_code = bytes[3];
        let parameter = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let payload_length = u64::from_be_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11],
            bytes[12], bytes[13], bytes[14], bytes[15],
        ]);

        Ok(Self {
            message_type,
            control_code,
            parameter,
            payload_length,
        })
    }

    pub fn to_bytes(&self) -> [u8; HISLIP_HEADER_LEN] {
        let mut buf = [0u8; HISLIP_HEADER_LEN];
        buf[0..2].copy_from_slice(&HISLIP_PROLOGUE);
        buf[2] = self.message_type.to_u8();
        buf[3] = self.control_code;
        buf[4..8].copy_from_slice(&self.parameter.to_be_bytes());
        buf[8..16].copy_from_slice(&self.payload_length.to_be_bytes());
        buf
    }
}
