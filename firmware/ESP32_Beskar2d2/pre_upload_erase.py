# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
import os
import sys
import subprocess
from SCons.Script import Import # Ensure Import is available in SCons scripts

# This script is executed by PlatformIO before the firmware upload.
# Its purpose is to perform a full flash erase using esptool.py.

# The 'env' object is passed by SCons when this script is run as an extra_script.
Import("env")

# Use PlatformIO's internal method to get the path to the esptoolpy package
esptool_package_directory = env.PioPlatform().get_package_dir("tool-esptoolpy")

if not esptool_package_directory:
    print("Error: 'tool-esptoolpy' package directory not found.", file=sys.stderr)
    sys.exit(1)

# Construct the absolute path to esptool.py
esptool_path = os.path.join(esptool_package_directory, "esptool.py")

# Resolve the port PlatformIO ITSELF resolved, rather than demanding the project
# declare one. platformio.ini used to hardcode `upload_port = COM5` and this
# script hard-exited without it, so the two together made a Windows COM port a
# build requirement on every machine. $UPLOAD_PORT is filled by PlatformIO after
# auto-detection and by PLATFORMIO_UPLOAD_PORT when the operator names one, so
# reading it covers both without a tracked file to edit. PLAN-136.02.
upload_port = env.subst("$UPLOAD_PORT")
upload_speed = env.GetProjectOption("upload_speed")

if not upload_port:
    print("Error: no upload port. PlatformIO auto-detected none and none was given.", file=sys.stderr)
    print("Plug the board in, or name the port for this run:", file=sys.stderr)
    print("    PLATFORMIO_UPLOAD_PORT=/dev/ttyUSB0 pio run -t upload", file=sys.stderr)
    sys.exit(1) # esptool.py cannot erase a port that was never resolved

# Ensure upload_speed is a string, as subprocess.run expects string arguments
upload_speed_str = str(upload_speed)

# Construct the esptool.py command to erase the flash
erase_command = [
    sys.executable,  # Use the Python interpreter that PlatformIO is using
    esptool_path,    # Pass the full absolute path to esptool.py
    "--chip", "esp32", # Specify the chip type
    "--port", upload_port, # Use the explicitly defined upload port
    "--baud", upload_speed_str, # Use the explicitly defined baud rate (now as string)
    "erase_flash"    # The command to erase the entire flash
]

print("-" * 80)
print("Executing pre-upload script: Erasing entire flash memory...")
print("Command: " + " ".join(erase_command))
print("-" * 80)

try:
    # Execute the erase command
    result = subprocess.run(erase_command, check=True, capture_output=True, text=True)
    print(result.stdout)
    if result.stderr:
        print(result.stderr, file=sys.stderr)
    print("-" * 80)
    print("Flash erase successful. Proceeding with firmware upload.")
    print("-" * 80)
except subprocess.CalledProcessError as e:
    print(f"Error during flash erase: {e}", file=sys.stderr)
    print("esptool.py stdout:", e.stdout, file=sys.stderr)
    print("esptool.py stderr:", e.stderr, file=sys.stderr)
    sys.exit(1)
except FileNotFoundError:
    print("Error: Python interpreter or esptool.py not found. Ensure PlatformIO is correctly installed.", file=sys.stderr)
    sys.exit(1)
