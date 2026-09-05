#include <Arduino.h>
#include <Adafruit_SSD1306.h> // MODIFIED: Changed from U8glib to Adafruit_SSD1306
#include "common.h" // Include common.h to get OLED_I2C_ADDRESS
#include "TCA9548A.h" // Include YOUR TCA9548A library header
#include <Wire.h> // Include Wire.h for I2C communication checks

// Extern declarations for global objects (defined in main.ino)
extern Adafruit_SSD1306 *display; // MODIFIED: Changed from u8g to display, using Adafruit_SSD1306 pointer
extern TCA9548A *tca; // MODIFIED to extern pointer
extern SensorData currentSensorData; // Needed for display

bool init_oled_display() {
  Serial.println("OLED_INIT: Starting OLED initialization...");
  // Only attempt to open channel if multiplexer is initialized
  if (!is_i2c_multiplexer_initialized) {
    Serial.println("OLED_INIT: Multiplexer not initialized. Skipping OLED init.");
    return false;
  }

  // The 'display' object is now created in main.cpp's setup() before this function is called.
  // We just need to ensure it's not null.
  if (display == nullptr) {
    Serial.println("OLED_INIT: Error: Adafruit_SSD1306 object (display) is null!");
    return false;
  }

  Serial.print("OLED_INIT: Opening TCA Channel "); Serial.print(MUX_CHANNEL_OLED); Serial.println(" for OLED...");
  tca->openChannel(MUX_CHANNEL_OLED); // MODIFIED to use pointer
  delay(20); // MODIFIED: Increased delay to allow multiplexer to settle and bus to stabilize

  // Set I2C clock speed for the current channel.
  // This is important because some devices might not respond well to default fast speeds.
  Wire.setClock(100000); // Set to 100 kHz (standard mode)
  Serial.println("OLED_INIT: I2C clock set to 100kHz for OLED channel.");


  // --- NEW: Check for OLED device presence before calling display->begin() ---
  Serial.print("OLED_INIT: Checking for OLED (0x"); Serial.print(OLED_I2C_ADDRESS, HEX); Serial.print(") presence on Channel "); Serial.print(MUX_CHANNEL_OLED); Serial.println(" (Wire.beginTransmission)...");
  Wire.beginTransmission(OLED_I2C_ADDRESS); // Corrected: OLED_I2C_ADDRESS is now in common.h
  if (Wire.endTransmission() != 0) { // If endTransmission returns non-zero, device not found
    Serial.println("OLED not found at 0x3C!");
    tca->closeAll(); // MODIFIED to use pointer
    return false; // Return false on failure
  }
  Serial.println("OLED found. Proceeding with display->begin()...");
  // --- END NEW CHECK ---

  Serial.print("OLED_INIT: Initializing OLED Display (Channel "); Serial.print(MUX_CHANNEL_OLED + 1); Serial.println(") with display->begin()...");

  // Explicitly call display->begin() for robust initialization
  // SSD1306_SWITCHCAPVCC = generate display voltage from 3.3V internally
  if (!display->begin(SSD1306_SWITCHCAPVCC, OLED_I2C_ADDRESS)) { // MODIFIED: Changed to display->begin()
    Serial.println("Failed to initialize OLED!");
    tca->closeAll(); // MODIFIED to use pointer
    return false; // Return false on failure
  } else {
    Serial.println("Done.");
  }

  // Clear the display buffer.
  display->clearDisplay(); // MODIFIED
  display->display(); // MODIFIED
  Serial.println("OLED_INIT: Display cleared.");

  tca->closeAll(); // MODIFIED to use pointer
  Serial.println("OLED_INIT: OLED initialization complete.");
  return true; // Return true on success
}

void display_on_oled() {
  // Only attempt to display if OLED and multiplexer are initialized
  if (!is_oled_initialized || !is_i2c_multiplexer_initialized || display == nullptr) {
    // Serial.println("OLED_DISPLAY: OLED or Multiplexer not initialized. Skipping display update.");
    return; // Do nothing if OLED or multiplexer isn't ready
  }

  Serial.println("OLED_DISPLAY: Starting OLED display update cycle...");
  Serial.print("OLED_DISPLAY: Opening TCA Channel "); Serial.print(MUX_CHANNEL_OLED); Serial.println(" for OLED...");
  tca->openChannel(MUX_CHANNEL_OLED); // MODIFIED to use pointer
  delay(5); // Small delay for channel switching
  Wire.setClock(100000); // Set to 100 kHz (standard mode) for display operations

  display->clearDisplay(); // Clear display buffer

  display->setTextSize(1); // Smallest font
  display->setTextColor(SSD1306_WHITE); // White text
  display->setCursor(0, 0); // Start at top-left

  Serial.println("OLED_DISPLAY: Drawing sensor data...");
  // Display collected sensor data concisely
  display->println("Sensors:");

  display->print("F.Prox: "); display->print(currentSensorData.frontProximityCm, 1); display->println("cm");
  display->print("R.Prox: "); display->print(currentSensorData.rearProximityCm, 1); display->println("cm");
  display->print("AccX: "); display->print(currentSensorData.accelX, 2); display->println("G");
  display->print("AccY: "); display->print(currentSensorData.accelY, 2); display->println("G"); // Added AccY
  display->print("AccZ: "); display->print(currentSensorData.accelZ, 2); display->println("G"); // Added AccZ
  display->print("GyroX: "); display->print(currentSensorData.gyroX, 2); display->println("d/s"); // Added GyroX
  display->print("GyroY: "); display->print(currentSensorData.gyroY, 2); display->println("d/s"); // Added GyroY
  display->print("GyroZ: "); display->print(currentSensorData.gyroZ, 2); display->println("d/s");
  display->print("Temp: "); display->print(currentSensorData.temperature, 1); display->println("C");
  display->print("BLDC RPM: "); display->println(currentSensorData.bldc_rpm, 0);
  display->print("Vbus: "); display->print(currentSensorData.bldcVoltage, 2); display->print("V I: "); display->print(currentSensorData.bldcCurrent, 2); display->println("A");

  display->display(); // Actually update the display with the buffer contents

  tca->closeAll(); // MODIFIED to use pointer
  Serial.println("OLED_DISPLAY: OLED display update cycle finished.");
}
