//! CC600 / CC700 / CC700 Pro hardware layer (to become the `cc600-board` crate, see docs/PRODUCT.md).

#![no_std]

extern crate alloc;

pub mod ant;
pub mod ble;
pub mod board;
pub mod emmc;
pub mod gnss_uart;
pub mod panel;
pub mod storage;
pub mod touch;

#[cfg(feature = "hil-storage")]
pub mod hil_storage;
