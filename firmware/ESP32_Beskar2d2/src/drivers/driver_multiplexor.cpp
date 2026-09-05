#include <Arduino.h>
#include "TCA9548A.h" // Include YOUR TCA9548A library header
#include "common.h"
#include <Wire.h> // Include Wire.h for I2C communication checks

// Extern declaration for the global tca object (defined in main.ino)
extern TCA9548A *tca; // MODIFIED to extern pointer

// --- Function to scan all multiplexer channels for I2C devices ---
void i2c_scanner_mux_channel(uint8_t channel) { // Renamed and modified to be callable from main.cpp
  if (!is_i2c_multiplexer_initialized || !IS_I2C_SCANNER_ENABLED) {
    return; // Skip if multiplexer not initialized or scanner disabled
  }

  Serial.print("I2C_SCAN: Scanning TCA Channel ");
  Serial.print(channel);
  Serial.println("...");

  tca->openChannel(channel); // MODIFIED to use pointer
  delay(10); // Give time for the channel to switch

  byte error, address;
  int nDevices = 0;

  for (address = 1; address < 127; address++) {
    // The i2c_scanner expects the Wire.beginTransmission to return 0 on success
    Wire.beginTransmission(address);
    error = Wire.endTransmission();

    if (error == 0) {
      Serial.print("I2C_SCAN: Device found at 0x");
      if (address < 16) {
        Serial.print("0");
      }
      Serial.print(address, HEX);
      Serial.println(" !");
      nDevices++;
    } else if (error == 4) {
      Serial.print("I2C_SCAN: Unknown error at address 0x");
      if (address < 16) {
        Serial.print("0");
      }
      Serial.println(address, HEX);
    }
  }

  if (nDevices == 0) {
    Serial.println("I2C_SCAN: No I2C devices found on this channel.");
  } else {
    Serial.print("I2C_SCAN: Done scanning channel ");
    Serial.print(channel);
    Serial.print(". Found ");
    Serial.print(nDevices);
    Serial.println(" device(s).");
  }
  tca->closeAll(); // MODIFIED to use pointer // Close the channel after scanning
  delay(10); // Small delay before next operation
}


bool init_i2c_multiplexer() { // MODIFIED to return bool
  Serial.print("MUX_INIT: Initializing TCA9548A I2C Multiplexer...");
  
  // --- NEW: Check for Multiplexer device presence before tca->begin() ---
  // tca->begin(Wire) just sets up the Wire object pointer, it doesn't talk to the chip.
  // We need to probe the chip itself.
  Wire.beginTransmission(TCA9548A_I2C_ADDRESS);
  if (Wire.endTransmission() != 0) { // If endTransmission returns non-zero, device not found
    Serial.println("TCA9548A not found at 0x70!");
    return false; // Return false on failure
  }
  Serial.println("TCA9548A found. Proceeding with tca->begin()...");
  // --- END NEW CHECK ---

  // Use the begin method from your TCA9548A library
  // It takes a TwoWire instance, defaulting to 'Wire'
  tca->begin(Wire); // MODIFIED to use pointer
  Serial.println("Done.");

  // --- NEW: Call the scanner after successful multiplexer initialization (if enabled) ---
  // The scanner function is now external, so it's called from main.cpp setup()
  // to give full control over when it runs.

  return true; // Assume success if device was found and begin() called
}
