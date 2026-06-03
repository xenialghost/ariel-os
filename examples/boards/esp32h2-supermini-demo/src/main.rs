#![no_main]
#![no_std]
#![allow(unsafe_code)]

use ariel_os::{
    asynch::spawner,
    gpio::{Level, Output},
    log::{info, error},
    reexports::embassy_time,
    time::Timer,
};

use trouble_host::{
    connection::{PhySet, ScanConfig},
    prelude::{BdAddr, EventHandler, LeAdvReportsIter},
    scan::Scanner,
    Host,
};

use esp_hal::{
    peripherals::RMT,
    rmt::{PulseCode, Rmt, TxChannelConfig, TxChannelCreator},
    time::Rate,
    gpio::Level as HalLevel,
};

const T0H: u16 = 4;
const T0L: u16 = 8;
const T1H: u16 = 8;
const T1L: u16 = 5;

fn encode_byte(byte: u8, buf: &mut [PulseCode]) {
    for i in 0..8 {
        let bit = (byte >> (7 - i)) & 1 != 0;
        buf[i] = if bit {
            PulseCode::new(HalLevel::High, T1H, HalLevel::Low, T1L)
        } else {
            PulseCode::new(HalLevel::High, T0H, HalLevel::Low, T0L)
        };
    }
}

fn pixel_pulse_codes(r: u8, g: u8, b: u8, buf: &mut [PulseCode; 25]) {
    encode_byte(g, &mut buf[0..8]);
    encode_byte(r, &mut buf[8..16]);
    encode_byte(b, &mut buf[16..24]);
    buf[24] = PulseCode::end_marker();
}

fn hue_to_rgb(hue: u16) -> (u8, u8, u8) {
    let region = hue / 60;
    let remainder = ((hue - region * 60) * 16 / 60) as u8;
    match region {
        0 => (16, remainder, 0),
        1 => (16 - remainder, 16, 0),
        2 => (0, 16, remainder),
        3 => (0, 16 - remainder, 16),
        4 => (remainder, 0, 16),
        _ => (16, 0, 16 - remainder),
    }
}

#[ariel_os::task(autostart)]
async fn main_task() {
    info!("Starting ESP32-H2 Supermini Demo (BLE Scanner + RGB + Telemetry)");

    let spawner = spawner();
    spawner.spawn(rgb_task()).unwrap();
    spawner.spawn(telemetry_task()).unwrap();
    spawner.spawn(scanner_task()).unwrap();
}

#[ariel_os::task]
async fn rgb_task() {
    info!("Starting RGB Task...");

    let rmt = Rmt::new(
        unsafe { RMT::steal() },
        Rate::from_mhz(10),
    )
    .expect("RMT init failed")
    .into_async();

    let tx_config = TxChannelConfig::default().with_clk_divider(1);
    
    // Note: We steal GPIO8 here because Ariel OS currently wraps pins in high-level structs,
    // which cannot be directly passed to the esp-hal RMT `with_pin` function.
    let mut channel = rmt
        .channel0
        .configure_tx(&tx_config)
        .expect("RMT TX channel init failed")
        .with_pin(unsafe { esp_hal::peripherals::GPIO8::steal() });

    let mut hue: u16 = 0;
    let mut buf = [PulseCode::default(); 25];

    loop {
        let (r, g, b) = hue_to_rgb(hue);
        pixel_pulse_codes(r, g, b, &mut buf);

        if let Err(e) = channel.transmit(&buf).await {
            error!("RMT transmit failed: {:?}", e);
        }

        hue = (hue + 5) % 360;
        Timer::after_millis(20).await;
    }
}

#[ariel_os::task]
async fn telemetry_task() {
    info!("Starting Telemetry Task...");
    loop {
        let used = esp_alloc::HEAP.used();
        let free = esp_alloc::HEAP.free();
        info!("=== System Metrics ===");
        info!("Memory: {} bytes used, {} bytes free", used, free);
        info!("CPU Load: (Metrics unavailable during WFI idle)");
        info!("======================");

        Timer::after_secs(30).await;
    }
}

#[ariel_os::task]
async fn scanner_task() {
    info!("Starting BLE Scanner Task...");
    
    // Note: Stealing GPIO13 to avoid conflicts with board definitions
    let mut led = esp_hal::gpio::Output::new(unsafe { esp_hal::peripherals::GPIO13::steal() }, esp_hal::gpio::Level::Low, esp_hal::gpio::OutputConfig::default());

    let stack = ariel_os::ble::ble_stack().await;

    let Host {
        central,
        mut runner,
        ..
    } = stack.build();

    let printer = Printer {
        seen: core::cell::RefCell::new(heapless::FnvIndexSet::new()),
    };
    
    let mut scanner = Scanner::new(central);
    
    let _ = embassy_futures::join::join(runner.run_with_handler(&printer), async {
        loop {
            led.set_high();
            info!("Scanning for 3 seconds...");
            
            let config = ScanConfig::<'_> {
                active: true,
                phys: PhySet::M1,
                interval: embassy_time::Duration::from_millis(100),
                window: embassy_time::Duration::from_millis(50),
                ..Default::default()
            };
            
            if let Ok(_session) = scanner.scan(&config).await {
                embassy_time::Timer::after_secs(3).await;
            } else {
                error!("Failed to start BLE scan");
            }
            
            led.set_low();
            info!("Scan paused. Waiting 10 seconds...");
            Timer::after_secs(10).await;
        }
    })
    .await;
}

struct Printer {
    seen: core::cell::RefCell<heapless::FnvIndexSet<BdAddr, 128>>,
}

impl EventHandler for Printer {
    fn on_adv_reports(&self, mut it: LeAdvReportsIter<'_>) {
        let mut seen = self.seen.borrow_mut();
        while let Some(Ok(report)) = it.next() {
            if !seen.contains(&report.addr) {
                info!("discovered: {:?}", report.addr);
                let _ = seen.insert(report.addr);
            }
        }
    }
}
