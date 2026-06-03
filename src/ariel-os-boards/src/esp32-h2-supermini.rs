// @generated

pub mod pins {
    use ariel_os_hal::hal::peripherals;
    ariel_os_hal::define_peripherals!(
        LedPeripherals { blue_led0 : GPIO13, rgb_led0 : GPIO8, }
    );
    ariel_os_hal::define_peripherals!(ButtonPeripherals { button0 : GPIO9, });
}
#[allow(unused_variables)]
pub fn init(peripherals: &mut ariel_os_hal::hal::OptionalPeripherals) {}
