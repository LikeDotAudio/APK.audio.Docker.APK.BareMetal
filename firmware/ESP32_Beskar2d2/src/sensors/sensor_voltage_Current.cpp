#include <Arduino.h>
#include <Adafruit_INA219.h>
#include <TCA9548A.h>
#include "common.h" // Include common.h to get INA219_I2C_ADDRESSES
#include <Wire.h> // Include Wire.h for I2C communication checks

// Extern declarations for global objects (defined in main.ino)
extern Adafruit_INA219 *ina219_hbridge_1; // MODIFIED to extern pointer
extern Adafruit_INA219 *ina219_hbridge_2; // MODIFIED to extern pointer
extern Adafruit_INA219 *ina219_bldc_power; // MODIFIED to extern pointer
extern TCA9548A *tca; // MODIFIED to extern pointer

bool init_voltage_current_sensors() { // MODIFIED to return bool
  Serial.println("INA219_INIT: Starting Voltage/Current Sensor initialization...");
  if (!is_i2c_multiplexer_initialized) {
    Serial.println("INA219_INIT: Multiplexer not initialized. Skipping INA219 init.");
    return false;
  }

  bool all_initialized = true;

  // --- H-Bridge Monitors (Channel 7) ---
  Serial.print("INA219_INIT: Opening TCA Channel "); Serial.print(MUX_CHANNEL_HBRIDGE_INA219S); Serial.println(" for H-Bridge INA219s...");
  tca->openChannel(MUX_CHANNEL_HBRIDGE_INA219S); // MODIFIED to use pointer
  delay(5); // Small delay for channel switching

  // INA219 #1
  Serial.print("INA219_INIT: Checking for H-Bridge INA219 #1 (0x"); Serial.print(INA219_HBRIDGE1_I2C_ADDRESS, HEX); Serial.print(") presence on Channel "); Serial.print(MUX_CHANNEL_HBRIDGE_INA219S); Serial.println(" (Wire.beginTransmission)...");
  Wire.beginTransmission(INA219_HBRIDGE1_I2C_ADDRESS); // Corrected: INA219_HBRIDGE1_I2C_ADDRESS is now in common.h
  if (Wire.endTransmission() != 0) {
    Serial.println("INA219 #1 not found at 0x40!");
    all_initialized = false;
  } else {
    Serial.println("INA219 #1 found. Attempting ina219_hbridge_1->begin()...");
    if (!ina219_hbridge_1->begin()) { // MODIFIED to use pointer
      Serial.println("Failed to initialize INA219 #1 after detection!");
      all_initialized = false;
    } else {
      Serial.println("INA219 #1 initialized successfully.");
    }
  }

  // INA219 #2
  Serial.print("INA219_INIT: Checking for H-Bridge INA219 #2 (0x"); Serial.print(INA219_HBRIDGE2_I2C_ADDRESS, HEX); Serial.print(") presence on Channel "); Serial.print(MUX_CHANNEL_HBRIDGE_INA219S); Serial.println(" (Wire.beginTransmission)...");
  Wire.beginTransmission(INA219_HBRIDGE2_I2C_ADDRESS); // Corrected: INA219_HBRIDGE2_I2C_ADDRESS is now in common.h
  if (Wire.endTransmission() != 0) {
    Serial.println("INA219 #2 not found at 0x41!");
    all_initialized = false;
  } else {
    Serial.println("INA219 #2 found. Attempting ina219_hbridge_2->begin()...");
    if (!ina219_hbridge_2->begin()) { // MODIFIED to use pointer
      Serial.println("Failed to initialize INA219 #2 after detection!");
      all_initialized = false;
    } else {
      Serial.println("INA219 #2 initialized successfully.");
    }
  }

  // --- BLDC Power Monitor (Channel 8) ---
  Serial.print("INA219_INIT: Opening TCA Channel "); Serial.print(MUX_CHANNEL_BLDC_INA219); Serial.println(" for BLDC INA219...");
  tca->openChannel(MUX_CHANNEL_BLDC_INA219); // MODIFIED to use pointer
  delay(5); // Small delay for channel switching

  // BLDC INA219
  Serial.print("INA219_INIT: Checking for BLDC INA219 (0x"); Serial.print(INA219_BLDC_POWER_I2C_ADDRESS, HEX); Serial.print(") presence on Channel "); Serial.print(MUX_CHANNEL_BLDC_INA219); Serial.println(" (Wire.beginTransmission)...");
  Wire.beginTransmission(INA219_BLDC_POWER_I2C_ADDRESS);
  if (Wire.endTransmission() != 0) {
    Serial.println("BLDC INA219 not found at 0x40!");
    all_initialized = false;
  } else {
    Serial.println("BLDC INA219 found. Attempting ina219_bldc_power->begin()...");
    if (!ina219_bldc_power->begin()) { // MODIFIED to use pointer
      Serial.println("Failed to initialize BLDC INA219 after detection!");
      all_initialized = false;
    } else {
      Serial.println("BLDC INA219 initialized successfully.");
    }
  }

  tca->closeAll(); // MODIFIED to use pointer
  Serial.println("INA219_INIT: Voltage/Current Sensor initialization complete. Overall success: " + String(all_initialized ? "true" : "false"));
  
  return all_initialized; // Return true only if all successfully initialized
}

void read_ina219_data(Adafruit_INA219 &ina, float &voltage, float &current) {
  // Defensive check: only read if the overall INA219 sensors were initialized
  // This prevents potential crashes if an uninitialized 'ina' object is passed
  // and attempts to read from a non-existent sensor.
  if (!are_voltage_current_sensors_initialized) {
    // Serial.println("INA219_READ: Voltage/Current sensors not initialized. Returning 0.0.");
    voltage = 0.0;
    current = 0.0;
    return;
  }
  
  // This function assumes the correct TCA channel is ALREADY open for 'ina'
  // and will be closed by the calling function or default channel opened.
  voltage = ina.getBusVoltage_V();
  current = ina.getCurrent_mA() / 1000.0; // Convert to Amps
}
