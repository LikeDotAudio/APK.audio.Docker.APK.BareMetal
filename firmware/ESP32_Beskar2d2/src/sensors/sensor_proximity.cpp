#include <Arduino.h>
#include <TCA9548A.h>
#include "common.h"
#include <Wire.h> // Include Wire.h for I2C communication checks

// Extern declaration for the global tca object (defined in main.ino)
extern TCA9548A *tca; // MODIFIED to extern pointer

// --- Proximity Sensor Functions (on TCA Channels 2 & 3) ---
// Assuming I2C proximity sensors (e.g., VL53L0X or similar)
// For demo, we'll return dummy values. Replace with actual sensor code.
bool init_proximity_sensors() { // MODIFIED to return bool
  Serial.println("PROX_INIT: Starting Proximity Sensor initialization...");
  if (!is_i2c_multiplexer_initialized) {
    Serial.println("PROX_INIT: Multiplexer not initialized. Skipping Proximity Sensor init.");
    return false;
  }

  bool success = true;

  // Front Proximity (Channel 2)
  Serial.print("PROX_INIT: Opening TCA Channel "); Serial.print(MUX_CHANNEL_FRONT_PROXIMITY); Serial.println(" for Front Proximity Sensor...");
  tca->openChannel(MUX_CHANNEL_FRONT_PROXIMITY); // MODIFIED to use pointer
  delay(5); // Small delay for channel switching

  // --- NEW: Dummy check for device presence (replace with actual sensor.begin() check) ---
  Serial.print("PROX_INIT: Checking for Front Proximity Sensor presence on Channel "); Serial.print(MUX_CHANNEL_FRONT_PROXIMITY); Serial.println(" (Dummy)...");
  // If you had a real sensor like VL53L0X, you'd do:
  // Wire.beginTransmission(VL53L0X_FRONT_I2C_ADDRESS);
  // if (Wire.endTransmission() != 0) { Serial.println("Failed!"); success = false; } else { Serial.println("Found."); }
  // For now, we'll assume it's "found" if the channel opens without crashing.
  Serial.println("Done (Dummy Check).");
  // --- END NEW CHECK ---

  // Rear Proximity (Channel 3)
  Serial.print("PROX_INIT: Opening TCA Channel "); Serial.print(MUX_CHANNEL_REAR_PROXIMITY); Serial.println(" for Rear Proximity Sensor...");
  tca->openChannel(MUX_CHANNEL_REAR_PROXIMITY); // MODIFIED to use pointer
  delay(5); // Small delay for channel switching

  Serial.print("PROX_INIT: Checking for Rear Proximity Sensor presence on Channel "); Serial.print(MUX_CHANNEL_REAR_PROXIMITY); Serial.println(" (Dummy)...");
  // Wire.beginTransmission(VL53L0X_REAR_I2C_ADDRESS);
  // if (Wire.endTransmission() != 0) { Serial.println("Failed!"); success = false; } else { Serial.println("Found."); }
  Serial.println("Done (Dummy Check).");

  tca->closeAll(); // MODIFIED to use pointer
  Serial.println("PROX_INIT: Proximity Sensor initialization complete.");
  return success;
}

float read_front_proximity() {
  if (!are_proximity_sensors_initialized || !is_i2c_multiplexer_initialized) {
    // Serial.println("PROX_READ: Proximity sensors not initialized. Returning 0.0.");
    return 0.0;
  }
  tca->openChannel(MUX_CHANNEL_FRONT_PROXIMITY); // MODIFIED to use pointer
  float distance = random(10, 100) / 10.0; // Dummy value
  tca->closeAll(); // MODIFIED to use pointer
  return distance;
}

float read_rear_proximity() {
  if (!are_proximity_sensors_initialized || !is_i2c_multiplexer_initialized) {
    // Serial.println("PROX_READ: Proximity sensors not initialized. Returning 0.0.");
    return 0.0;
  }
  tca->openChannel(MUX_CHANNEL_REAR_PROXIMITY); // MODIFIED to use pointer
  float distance = random(10, 100) / 10.0; // Dummy value
  tca->closeAll(); // MODIFIED to use pointer
  return distance;
}
