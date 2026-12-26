//! プロジェクトに依存しない WAV 入出力とオフラインのレート変換。
mod reader;
mod resample;
mod writer;

pub use reader::{Encoding, WavReader};
pub use resample::resample;
pub use writer::{header, Format, WavWriter};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid WAV header or frame alignment")]
    Invalid,
    #[error("unsupported WAV encoding")]
    Unsupported,
    #[error("WAV exceeds the 4 GiB limit (RF64 required)")]
    TooLarge,
    #[error("sample rates must be positive")]
    Rate,
}

fn layout(channels: u16, rate: u32, bits: u16) -> Result<(u16, u32), Error> {
    let align = channels.checked_mul(bits / 8).ok_or(Error::Invalid)?;
    let speed = rate.checked_mul(u32::from(align)).ok_or(Error::Invalid)?;
    if speed == 0 {
        return Err(Error::Invalid);
    }
    Ok((align, speed))
}
