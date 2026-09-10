#include "common.h"         // Include our common definitions and prototypes
#include <Arduino.h>        // For Serial.println etc.
#include <Adafruit_INA219.h> // Required for Adafruit_INA219 type

// Extern declarations from common.h allow us to use these globally defined objects
extern Adafruit_INA219 *ina219_hbridge_1; // MODIFIED to extern pointer
extern Adafruit_INA219 *ina219_hbridge_2; // MODIFIED to extern pointer
extern Adafruit_INA219 *ina219_bldc_power; // MODIFIED to extern pointer
extern Adafruit_MPU6050 *mpu; // MODIFIED to extern pointer
extern TCA9548A *tca; // MODIFIED to extern pointer
extern Adafruit_SSD1306 *display; // MODIFIED: Changed from u8g to display, using Adafruit_SSD1306 pointer

// Global SensorData instance is defined in main.cpp, we just use the extern here
extern SensorData currentSensorData;

// Static variables for rate-limiting debug messages
static unsigned long lastProximityDebugPrint = 0;
static unsigned long lastAccelerometerDebugPrint = 0;
static unsigned long lastVoltageCurrentDebugPrint = 0;
static unsigned long lastHallDebugPrint = 0;


// --- Function to Collect All Sensor Data ---
void collect_all_sensor_data() {
  // Only print "Starting data collection cycle..." if it's not too frequent
  static unsigned long lastCollectionCyclePrint = 0;
  if (millis() - lastCollectionCyclePrint >= DEBUG_PRINT_INTERVAL_MS) {
    Serial.println("COLLECT: Starting data collection cycle...");
    lastCollectionCyclePrint = millis();
  }


  // Collect proximity sensor data
  if (are_proximity_sensors_initialized) {
    // Serial.println("COLLECT: Reading front proximity sensor..."); // Too verbose, remove
    currentSensorData.frontProximityCm = read_front_proximity();
    // Serial.println("COLLECT: Reading rear proximity sensor..."); // Too verbose, remove
    currentSensorData.rearProximityCm = read_rear_proximity();
  } else {
    currentSensorData.frontProximityCm = 0.0; // Default to 0 if not initialized
    currentSensorData.rearProximityCm = 0.0;
    if (millis() - lastProximityDebugPrint >= DEBUG_PRINT_INTERVAL_MS) {
      Serial.println("COLLECT: Proximity sensors not initialized. Skipping reads.");
      lastProximityDebugPrint = millis();
    }
  }

  // Collect accelerometer and gyroscope data, including temperature
  if (is_accelerometer_initialized) {
    // Serial.println("COLLECT: Reading accelerometer and gyroscope..."); // Too verbose, remove
    tca->openChannel(MUX_CHANNEL_ACCELEROMETER); // MODIFIED to use pointer
    read_accelerometer(
      currentSensorData.accelX,
      currentSensorData.accelY,
      currentSensorData.accelZ,
      currentSensorData.gyroX,
      currentSensorData.gyroY,
      currentSensorData.gyroZ,
      currentSensorData.temperature
    );
    tca->closeAll(); // MODIFIED to use pointer // Close channel after use
  } else {
    currentSensorData.accelX = 0.0;
    currentSensorData.accelY = 0.0;
    currentSensorData.accelZ = 0.0;
    currentSensorData.gyroX = 0.0;
    currentSensorData.gyroY = 0.0;
    currentSensorData.gyroZ = 0.0;
    currentSensorData.temperature = 0.0;
    if (millis() - lastAccelerometerDebugPrint >= DEBUG_PRINT_INTERVAL_MS) {
      Serial.println("COLLECT: Accelerometer not initialized. Skipping reads.");
      lastAccelerometerDebugPrint = millis();
    }
  }

  // Collect voltage and current sensor data
  if (are_voltage_current_sensors_initialized) {
    // Serial.println("COLLECT: Reading H-Bridge INA219 #1..."); // Too verbose, remove
    tca->openChannel(MUX_CHANNEL_HBRIDGE_INA219S); // MODIFIED to use pointer
    read_ina219_data(*ina219_hbridge_1, currentSensorData.hbridge1Voltage, currentSensorData.hbridge1Current); // MODIFIED to dereference pointer
    // Serial.println("COLLECT: Reading H-Bridge INA219 #2..."); // Too verbose, remove
    read_ina219_data(*ina219_hbridge_2, currentSensorData.hbridge2Voltage, currentSensorData.hbridge2Current); // MODIFIED to dereference pointer
    tca->closeAll(); // MODIFIED to use pointer // Close channel after use

    // Serial.println("COLLECT: Reading BLDC Power INA219..."); // Too verbose, remove
    tca->openChannel(MUX_CHANNEL_BLDC_INA219); // MODIFIED to use pointer // Select Channel 8 for BLDC INA219
    read_ina219_data(*ina219_bldc_power, currentSensorData.bldcVoltage, currentSensorData.bldcCurrent); // MODIFIED to dereference pointer
    // Assuming 24V power supply is measured by the same BLDC INA219 for now, or set to 0
    currentSensorData.power24vVoltage = currentSensorData.bldcVoltage;
    currentSensorData.power24vCurrent = currentSensorData.bldcCurrent;
    tca->closeAll(); // MODIFIED to use pointer // Close channel after use
  } else {
    currentSensorData.hbridge1Voltage = 0.0;
    currentSensorData.hbridge1Current = 0.0;
    currentSensorData.hbridge2Voltage = 0.0;
    currentSensorData.hbridge2Current = 0.0;
    currentSensorData.bldcVoltage = 0.0;
    currentSensorData.bldcCurrent = 0.0;
    currentSensorData.power24vVoltage = 0.0;
    currentSensorData.power24vCurrent = 0.0;
    if (millis() - lastVoltageCurrentDebugPrint >= DEBUG_PRINT_INTERVAL_MS) {
      Serial.println("COLLECT: Voltage/Current sensors not initialized. Skipping reads.");
      lastVoltageCurrentDebugPrint = millis();
    }
  }

  // Read Hall Sensors & Calculate RPM
  if (are_hall_sensors_initialized) {
    // Serial.println("COLLECT: Reading Hall sensor states..."); // Too verbose, remove
    read_hall_states();
    // Serial.println("COLLECT: Calculating BLDC RPM..."); // Too verbose, remove
    calculate_bldc_rpm(); // Updates currentSensorData.bldc_rpm
  } else {
    currentSensorData.hall_state_a = 0;
    currentSensorData.hall_state_b = 0;
    currentSensorData.hall_state_c = 0;
    currentSensorData.bldc_rpm = 0.0;
    if (millis() - lastHallDebugPrint >= DEBUG_PRINT_INTERVAL_MS) {
      Serial.println("COLLECT: Hall sensors not initialized. Skipping reads.");
      lastHallDebugPrint = millis();
    }
  }
  // Only print "Data collection cycle complete." if it's not too frequent
  if (millis() - lastCollectionCyclePrint >= DEBUG_PRINT_INTERVAL_MS) { // Re-check as interval might have passed
    Serial.println("COLLECT: Data collection cycle complete.");
  }
}
