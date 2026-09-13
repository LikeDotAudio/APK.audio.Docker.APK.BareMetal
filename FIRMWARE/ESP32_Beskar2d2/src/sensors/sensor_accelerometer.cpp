#include <Arduino.h>
#include <Adafruit_MPU6050.h>
#include <Adafruit_Sensor.h>
#include <TCA9548A.h>
#include "common.h" // Include common.h to get MPU6050_I2C_ADDRESS and calibration defines
#include <Wire.h> // Include Wire.h for I2C communication checks

// Extern declarations for global objects (defined in main.ino)
extern Adafruit_MPU6050 *mpu;
extern TCA9548A *tca;

// Global Calibration Offsets (DEFINED here, declared extern in common.h)
float accelOffsetX = 0.0, accelOffsetY = 0.0, accelOffsetZ = 0.0;
float gyroOffsetX = 0.0, gyroOffsetY = 0.0, gyroOffsetZ = 0.0;


bool init_accelerometer() {
  Serial.println("ACCEL_INIT: Starting MPU6050 Accelerometer initialization...");
  if (!is_i2c_multiplexer_initialized) {
    Serial.println("ACCEL_INIT: Multiplexer not initialized. Skipping Accelerometer init.");
    return false;
  }

  Serial.print("ACCEL_INIT: Opening TCA Channel "); Serial.print(MUX_CHANNEL_ACCELEROMETER); Serial.println(" for MPU6050...");
  tca->openChannel(MUX_CHANNEL_ACCELEROMETER);
  delay(5); // Small delay to allow multiplexer to settle

  // --- NEW: Check for MPU6050 device presence before calling mpu->begin() ---
  Serial.print("ACCEL_INIT: Checking for MPU6050 (0x"); Serial.print(MPU6050_I2C_ADDRESS, HEX); Serial.print(") presence on Channel "); Serial.print(MUX_CHANNEL_ACCELEROMETER); Serial.println(" (Wire.beginTransmission)...");
  Wire.beginTransmission(MPU6050_I2C_ADDRESS);
  if (Wire.endTransmission() != 0) { // If endTransmission returns non-zero, device not found
    Serial.println("MPU6050 not found at 0x68!");
    tca->closeAll();
    return false; // Return false on failure
  }
  Serial.println("MPU6050 found. Proceeding with mpu->begin()...");
  // --- END NEW CHECK ---

  Serial.print("ACCEL_INIT: Initializing MPU6050 with mpu->begin()...");
  if (!mpu->begin()) {
    Serial.println("Failed to initialize MPU6050!");
    tca->closeAll();
    return false; // Return false on failure
  } else {
    Serial.println("Done.");
    mpu->setAccelerometerRange(MPU6050_RANGE_8_G);
    mpu->setGyroRange(MPU6050_RANGE_500_DEG);
    mpu->setFilterBandwidth(MPU6050_BAND_21_HZ);
  }
  tca->closeAll();
  Serial.println("ACCEL_INIT: MPU6050 Accelerometer initialization complete.");
  return true; // Return true on success
}

// --- NEW: Calibration Function for Accelerometer and Gyroscope ---
void calibrate_accelerometer_gyro() {
  Serial.println("\nCALIBRATION: Starting MPU6050 calibration. Keep sensor still and flat...");
  
  if (!is_accelerometer_initialized || !is_i2c_multiplexer_initialized) {
    Serial.println("CALIBRATION: MPU6050 or multiplexer not initialized. Skipping calibration.");
    return;
  }

  // Open the MUX channel for the MPU6050
  tca->openChannel(MUX_CHANNEL_ACCELEROMETER);
  delay(100); // Give some time for the channel to stabilize

  float sumAccX = 0, sumAccY = 0, sumAccZ = 0;
  float sumGyroX = 0, sumGyroY = 0, sumGyroZ = 0;

  sensors_event_t a, g, temp_event;

  // Take multiple samples
  for (int i = 0; i < CALIBRATION_SAMPLES; i++) {
    mpu->getEvent(&a, &g, &temp_event);
    sumAccX += a.acceleration.x;
    sumAccY += a.acceleration.y;
    sumAccZ += a.acceleration.z;
    sumGyroX += g.gyro.x;
    sumGyroY += g.gyro.y;
    sumGyroZ += g.gyro.z;
    delay(5); // Small delay between readings
  }

  // Calculate averages
  accelOffsetX = sumAccX / CALIBRATION_SAMPLES;
  accelOffsetY = sumAccY / CALIBRATION_SAMPLES;
  // For Z-axis, assume 1G is acting downwards (or upwards if inverted).
  // If the sensor is flat on a table, Z should read +1G (or -1G if mounted upside down).
  // We subtract 1.0G from the average Z to get the offset for a "1G" reading.
  accelOffsetZ = (sumAccZ / CALIBRATION_SAMPLES) - 1.0; 

  // Gyroscope offsets are simply the average readings when stationary
  const float RADIANS_TO_DEGREES_CONVERSION = 180.0 / PI;
  gyroOffsetX = (sumGyroX / CALIBRATION_SAMPLES) * RADIANS_TO_DEGREES_CONVERSION;
  gyroOffsetY = (sumGyroY / CALIBRATION_SAMPLES) * RADIANS_TO_DEGREES_CONVERSION;
  gyroOffsetZ = (sumGyroZ / CALIBRATION_SAMPLES) * RADIANS_TO_DEGREES_CONVERSION;

  Serial.println("CALIBRATION: Calibration complete!");
  Serial.print("CALIBRATION: Accel Offsets (G): X="); Serial.print(accelOffsetX, 3);
  Serial.print(", Y="); Serial.print(accelOffsetY, 3);
  Serial.print(", Z="); Serial.println(accelOffsetZ, 3);
  Serial.print("CALIBRATION: Gyro Offsets (deg/s): X="); Serial.print(gyroOffsetX, 3);
  Serial.print(", Y="); Serial.print(gyroOffsetY, 3);
  Serial.print(", Z="); Serial.println(gyroOffsetZ, 3);

  tca->closeAll(); // Close the MUX channel
}

void read_accelerometer(float &accX, float &accY, float &accZ, float &gyX, float &gyY, float &gyZ, float &temp) {
  if (!is_accelerometer_initialized || !is_i2c_multiplexer_initialized) {
    accX = accY = accZ = gyX = gyY = gyZ = temp = 0.0;
    return;
  }
  tca->openChannel(MUX_CHANNEL_ACCELEROMETER);
  sensors_event_t a, g, temp_event;
  mpu->getEvent(&a, &g, &temp_event);

  // --- Apply Calibration Offsets ---
  accX = a.acceleration.x - accelOffsetX;
  accY = a.acceleration.y - accelOffsetY;
  accZ = a.acceleration.z - accelOffsetZ; // Z-axis offset accounts for 1G gravity

  const float RADIANS_TO_DEGREES_CONVERSION = 180.0 / PI;
  gyX = (g.gyro.x * RADIANS_TO_DEGREES_CONVERSION) - gyroOffsetX;
  gyY = (g.gyro.y * RADIANS_TO_DEGREES_CONVERSION) - gyroOffsetY;
  gyZ = (g.gyro.z * RADIANS_TO_DEGREES_CONVERSION) - gyroOffsetZ;

  temp = temp_event.temperature;

  /* --- Debug prints for raw sensor event data (after applying offsets) ---
  Serial.print("ACCEL_READ_DEBUG: Calibrated Accel (G): X="); Serial.print(accX, 2);
  Serial.print(", Y="); Serial.print(accY, 2);
  Serial.print(", Z="); Serial.println(accZ, 2);

  Serial.print("ACCEL_READ_DEBUG: Calibrated Gyro (deg/s): X="); Serial.print(gyX, 2);
  Serial.print(", Y="); Serial.print(gyY, 2);
  Serial.print(", Z="); Serial.println(gyZ, 2);

  Serial.print("ACCEL_READ_DEBUG: Raw Temp (C): "); Serial.println(temp_event.temperature, 1);
  // --- END NEW DEBUG PRINTS ---
*/
  tca->closeAll();
}
