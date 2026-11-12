# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""4_USB, 5_Serial and 6_GPIO: the device buses.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import os

from .common import DASH, natural_key, read_link, read_text, render_frame, render_table



# --------------------------------------------------------------------------
# 4 · USB
# --------------------------------------------------------------------------

USB_CLASSES = {
    '00': 'per-interface', '01': 'audio', '02': 'communications', '03': 'HID',
    '05': 'physical', '06': 'image', '07': 'printer', '08': 'mass storage',
    '09': 'hub', '0a': 'CDC data', '0b': 'smart card', '0e': 'video',
    '10': 'audio/video', '11': 'billboard', 'dc': 'diagnostic',
    'e0': 'wireless', 'ef': 'miscellaneous', 'fe': 'application', 'ff': 'vendor',
}


def report_usb():
    rows = []
    for path in sorted(glob.glob('/sys/bus/usb/devices/*')):
        # An entry with no idVendor is an interface, not a device.
        vendor_id = read_text(f'{path}/idVendor', '')
        if not vendor_id:
            continue
        device_class = read_text(f'{path}/bDeviceClass', '').lower()
        rows.append({
            '_row_state': 'online',
            'port': os.path.basename(path),
            'bus': read_text(f'{path}/busnum'),
            'device': read_text(f'{path}/devnum'),
            'vid:pid': f"{vendor_id}:{read_text(f'{path}/idProduct', '')}",
            'manufacturer': read_text(f'{path}/manufacturer'),
            'product': read_text(f'{path}/product'),
            'serial': read_text(f'{path}/serial'),
            'class': USB_CLASSES.get(device_class, device_class or DASH),
            'speed': f"{read_text(f'{path}/speed')} Mb/s",
            'power': read_text(f'{path}/bMaxPower'),
            'driver': read_link(f'{path}/driver'),
        })
    return render_frame('USB', 'Every device on this machine\'s USB busses', {
        'Devices': render_table('Enumerated USB devices, hubs included', 'USB/Devices', rows),
    })


# --------------------------------------------------------------------------
# 5 · Serial
# --------------------------------------------------------------------------

# `type` on an 8250 port is the UART the kernel probed for. 0 is PORT_UNKNOWN —
# a slot the chipset declares and nothing is wired to.
UART_TYPES = {
    '0': 'unknown', '1': '8250', '2': '16450', '3': '16550', '4': '16550A',
    '5': 'Cirrus', '6': '16650', '7': '16650V2', '8': '16750', '9': 'Startech',
    '10': '16C950/954', '11': 'ST16654', '12': 'XR16850', '13': 'RSA',
    '14': 'NS16550A', '15': 'XSCALE', '16': 'RM9000', '17': 'OCTEON',
    '18': 'AR7', '19': 'U6_16550A',
}


def tty_driver(path):
    """The driver actually bound to a port.

    Modern kernels interpose a `serial-base` port device, so `device/driver`
    on an 8250 answers the useless name `port`. The real driver — serial8250,
    ftdi_sio, cdc_acm — is one level up.
    """
    driver = read_link(f'{path}/device/driver')
    if driver in ('port', DASH):
        parent = read_link(f'{path}/device/../driver')
        if parent not in (DASH, 'port'):
            return parent
        return read_link(f'{path}/device/../../driver', driver)
    return driver


def report_serial():
    by_id = {}
    for link in glob.glob('/dev/serial/by-id/*'):
        try:
            by_id[os.path.basename(os.path.realpath(link))] = os.path.basename(link)
        except OSError:
            continue

    rows = []
    for path in sorted(glob.glob('/sys/class/tty/tty*')):
        name = os.path.basename(path)
        # Only ttys with a real device behind them are ports; the rest are
        # virtual consoles, and a connection map has no use for those.
        if not os.path.exists(f'{path}/device'):
            continue
        port_type = read_text(f'{path}/type', '')
        if port_type == '0':
            continue  # A UART slot the kernel probed and found nothing behind.
        rows.append({
            '_row_state': 'online' if os.path.exists(f'/dev/{name}') else 'offline',
            'port': f'/dev/{name}',
            'driver': tty_driver(path),
            'uart': UART_TYPES.get(port_type, port_type or DASH),
            'by-id': by_id.get(name, DASH),
            'irq': read_text(f'{path}/irq'),
            'baud base': read_text(f'{path}/uartclk'),
        })
    return render_frame('Serial', 'Serial ports a control cable can land on', {
        'Ports': render_table('TTY devices with hardware behind them', 'Serial/Ports', rows),
    })


# --------------------------------------------------------------------------
# 6 · GPIO
# --------------------------------------------------------------------------

def report_gpio():
    """GPIO controllers, joined across the two sysfs views of the same chip.

    `/sys/class/gpio/gpiochipNNN` carries label, base and line count but is
    named by GPIO number; `/sys/bus/gpio/devices/gpiochipN` is named the way
    `/dev/gpiochipN` is but carries none of the attributes. Both hang off the
    same platform device, which is how a row gets both halves.
    """
    by_parent = {}
    for path in glob.glob('/sys/class/gpio/gpiochip*'):
        try:
            by_parent[os.path.realpath(f'{path}/device')] = path
        except OSError:
            continue

    rows = []
    for path in sorted(glob.glob('/sys/bus/gpio/devices/gpiochip*'), key=natural_key):
        name = os.path.basename(path)
        attributes = by_parent.get(os.path.dirname(os.path.realpath(path)), path)
        rows.append({
            '_row_state': 'online' if os.path.exists(f'/dev/{name}') else 'offline',
            'chip': name,
            'device': f'/dev/{name}',
            'label': read_text(f'{attributes}/label'),
            'lines': read_text(f'{attributes}/ngpio'),
            'base': read_text(f'{attributes}/base'),
            'char device': read_text(f'{path}/dev'),
            'firmware node': read_link(f'{path}/firmware_node'),
        })
    return render_frame('GPIO', 'Pin-level paths off this machine', {
        'Chips': render_table('GPIO controllers the kernel has bound', 'GPIO/Chips', rows),
    })
