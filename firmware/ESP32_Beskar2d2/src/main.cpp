/* Beskar2D2 astromech body controller — ESP32 (wemos_d1_mini32).
 *
 * OWNS one I2C bus behind a TCA9548A multiplexer, and everything on it: an
 * SSD1306 OLED, three INA219 current/voltage sensors (two H-bridges and the BLDC
 * supply) and an MPU6050 accelerometer. Every peripheral is a POINTER created in
 * setup() and left null when its probe fails, so a missing board degrades the
 * loop rather than hanging it. Also serves the status page in webpage.cpp.
 *
 * MUST NOT be built with `secrets.h` committed. That file is on disk and
 * untracked; `secrets.h.example` is the template and carries the two names
 * (WIFI_SSID, WIFI_PASSWORD) and no values.
 *
 * THE THREE NON-OBVIOUS CONSTRAINTS, all in platformio.ini:
 *   - `partitions.csv` is CUSTOM: 3 MB for app0 and 960 KB of SPIFFS, because
 *     the stock table cannot hold this binary. Changing it changes the flash map
 *     and orphans anything already in SPIFFS.
 *   - `pre_upload_erase.py` forces a FULL FLASH ERASE before every upload. That
 *     is deliberate — a partial flash across a partition-table change bricks the
 *     boot — and it means every upload also wipes NVS and SPIFFS.
 *   - `upload_port = COM5` is hardcoded. It is a Windows port name and it is
 *     wrong on any other machine.
 *
 * This is the ONE copy. `APK:Softapps/Beskar2d2.com/Software/ESP32/` held a
 * content-identical second one until 2026-08-29; `APK:BareMetal/` owns firmware.
 */

#include <Wire.h>             // Required for I2C communication
#include <Adafruit_SSD1306.h> // MODIFIED: For OLED display (Adafruit_SSD1306)
#include <Adafruit_INA219.h>  // For INA219 current/voltage sensors
#include <Adafruit_MPU6050.h> // For MPU6050 accelerometer
#include <Adafruit_Sensor.h>  // Required by Adafruit_MPU6050
#include <TCA9548A.h>         // For I2C multiplexer

#include "common.h"           // Include our common definitions and prototypes
#include "webpage.h"          // Include the web server header


// --- Global Objects (Declared as Pointers, Will be created in setup() if needed) ---
TCA9548A *tca = nullptr; // Initialize to nullptr
Adafruit_SSD1306 *display = nullptr; // MODIFIED: Changed from u8g to display, using Adafruit_SSD1306 pointer
Adafruit_INA219 *ina219_hbridge_1 = nullptr; // Initialize to nullptr
Adafruit_INA219 *ina219_hbridge_2 = nullptr; // Initialize to nullptr
Adafruit_INA219 *ina219_bldc_power = nullptr; // Initialize to nullptr
Adafruit_MPU6050 *mpu = nullptr; // Initialize to nullptr


// Hall Sensor global variables (used in ISRs)
volatile int hallStateA = 0;
volatile int hallStateB = 0;
volatile int hallStateC = 0;
volatile unsigned long lastHallChangeTime = 0;
volatile long hallChangeCount = 0;
float bldcRPM = 0.0;

// Global SensorData instance
SensorData currentSensorData;

// --- Global Flags for Hardware Initialization Status ---
// These flags will be set in setup() and checked in loop()
bool is_i2c_multiplexer_initialized = false;
bool is_oled_initialized = false;
bool are_proximity_sensors_initialized = false;
bool is_accelerometer_initialized = false;
bool are_voltage_current_sensors_initialized = false;
bool is_bldc_motor_driver_initialized = false;
bool is_l298_hbridge_initialized = false;
bool are_hall_sensors_initialized = false;

// Removed the definition of i2c_scanner_mux_channel from here.
// It is now defined only in driver_multiplexor.cpp

// Removed the definitions of accelOffsetX, accelOffsetY, accelOffsetZ,
// gyroOffsetX, gyroOffsetY, gyroOffsetZ from here.
// They are now defined only in sensor_accelerometer.cpp


// --- Hall Sensor Interrupt Service Routines (ISRs) ---
void IRAM_ATTR handleHallAInterrupt() {
  hallStateA = digitalRead(HALL_A_PIN);
  hallChangeCount++;
  lastHallChangeTime = micros();
}

void IRAM_ATTR handleHallBInterrupt() {
  hallStateB = digitalRead(HALL_B_PIN);
  hallChangeCount++;
  lastHallChangeTime = micros();
}

void IRAM_ATTR handleHallCInterrupt() {
  hallStateC = digitalRead(HALL_C_PIN);
  hallChangeCount++;
  lastHallChangeTime = micros();
}

// --- Setup Function ---
void setup() {
  // Initialize Serial communication FIRST, to get debug output as early as possible
  Serial.begin(115200);
  Serial.println("--- Starting ESP32 Circuit Control ---");
  Serial.println("SETUP: Serial communication initialized.");

  // Flag to track overall system readiness
  bool system_ready_critical = true; // For critical components like multiplexer, motors

  // Initialize main I2C bus
  Serial.println("SETUP: Initializing main I2C bus (Wire.begin)...");
  Wire.begin(I2C_SDA_PIN, I2C_SCL_PIN); // Wire.begin doesn't return a status
  delay(100); // Give I2C bus time to settle
  Serial.println("SETUP: I2C bus initialized.");

  // --- Dynamically create I2C device objects after Wire.begin() ---
  Serial.println("SETUP: Dynamically creating I2C device objects (excluding OLED for now)...");
  
  tca = new TCA9548A(TCA9548A_I2C_ADDRESS);
  // display (OLED) will be created later, inside the multiplexer check
  
  // Uncomment the next I2C device objects as you test them
  ina219_hbridge_1 = new Adafruit_INA219(INA219_HBRIDGE1_I2C_ADDRESS);
  ina219_hbridge_2 = new Adafruit_INA219(INA219_HBRIDGE2_I2C_ADDRESS);
  ina219_bldc_power = new Adafruit_INA219(INA219_BLDC_POWER_I2C_ADDRESS); // CORRECTED TYPO HERE
  mpu = new Adafruit_MPU6050(); // MODIFIED: Uncommented MPU6050 creation
  Serial.println("SETUP: I2C device objects created.");


  // Initialize I2C Multiplexer
  Serial.println("SETUP: Attempting to initialize TCA9548A I2C Multiplexer...");
  if (!init_i2c_multiplexer()) {
    Serial.println("SETUP: Error: TCA9548A I2C Multiplexer failed to initialize! Dependent I2C devices will be skipped.");
    is_i2c_multiplexer_initialized = false;
    system_ready_critical = false;
  } else {
    is_i2c_multiplexer_initialized = true;
    Serial.println("SETUP: TCA9548A I2C Multiplexer initialized successfully.");
  }

  // Initialize I2C Devices through the multiplexer (only if multiplexer is ready)
  if (is_i2c_multiplexer_initialized) {
    Serial.println("SETUP: Multiplexer is online. Initializing I2C devices...");

    // --- Run I2C Scanner on relevant channels ---
    // Enable IS_I2C_SCANNER_ENABLED in common.h to run these
    i2c_scanner_mux_channel(MUX_CHANNEL_OLED);
    i2c_scanner_mux_channel(MUX_CHANNEL_FRONT_PROXIMITY);
    i2c_scanner_mux_channel(MUX_CHANNEL_REAR_PROXIMITY);
    i2c_scanner_mux_channel(MUX_CHANNEL_ACCELEROMETER);
    i2c_scanner_mux_channel(MUX_CHANNEL_HBRIDGE_INA219S);
    i2c_scanner_mux_channel(MUX_CHANNEL_BLDC_INA219);
    // -------------------------------------------

    // --- CRITICAL CHANGE FOR OLED INITIALIZATION ORDER (Adafruit_SSD1306) ---
    // Create OLED object only AFTER multiplexer is initialized and its channel is opened
    Serial.println("SETUP: Opening OLED MUX channel before creating OLED object...");
    tca->openChannel(MUX_CHANNEL_OLED); // Open OLED channel BEFORE creating the OLED object
    delay(100); // Increased delay to allow multiplexer to settle and bus to stabilize significantly
    
    Serial.println("SETUP: Dynamically creating OLED object (Adafruit_SSD1306)...");
    // MODIFIED: Create Adafruit_SSD1306 object here
    display = new Adafruit_SSD1306(SCREEN_WIDTH, SCREEN_HEIGHT, &Wire, OLED_RESET_PIN);
    
    // It's good practice to close the channel immediately after object creation
    // if the 'begin' method handles re-opening it, or if you want to avoid
    // leaving it open unnecessarily. init_oled_display will open it again.
    tca->closeAll(); 
    Serial.println("SETUP: OLED MUX channel closed after object creation.");


    Serial.println("SETUP: Attempting to initialize OLED Display...");
    if (!init_oled_display()) {
      Serial.println("SETUP: Error: OLED Display failed to initialize!");
      is_oled_initialized = false;
    } else {
      is_oled_initialized = true;
      Serial.println("SETUP: OLED Display initialized successfully.");
    }

    // --- Uncomment this block to test Proximity Sensors ---
    Serial.println("SETUP: Attempting to initialize Proximity Sensors...");
    if (!init_proximity_sensors()) {
      Serial.println("SETUP: Error: Proximity Sensors failed to initialize!");
      are_proximity_sensors_initialized = false;
    } else {
      are_proximity_sensors_initialized = true;
      Serial.println("SETUP: Proximity Sensors initialized successfully.");
    }
    // --- End Proximity Sensors Block ---

    // --- Uncommented Accelerometer initialization ---
    Serial.println("SETUP: Attempting to initialize Accelerometer...");
    if (!init_accelerometer()) {
      Serial.println("SETUP: Error: Accelerometer failed to initialize!");
      is_accelerometer_initialized = false;
    } else {
      is_accelerometer_initialized = true;
      Serial.println("SETUP: Accelerometer initialized successfully.");
      // NEW: Perform initial calibration after successful MPU6050 initialization
      calibrate_accelerometer_gyro();
    }
    // --- End Accelerometer Block ---

    // --- Uncomment this block to test Voltage/Current Sensors ---
    Serial.println("SETUP: Attempting to initialize Voltage/Current Sensors...");
    if (!init_voltage_current_sensors()) {
      Serial.println("SETUP: Error: Voltage/Current Sensors failed to initialize!");
      are_voltage_current_sensors_initialized = false;
    } else {
      are_voltage_current_sensors_initialized = true;
      Serial.println("SETUP: Voltage/Current Sensors initialized successfully.");
    }
    // --- End Voltage/Current Sensors Block ---

  } else {
    Serial.println("SETUP: Skipping I2C device initialization due to multiplexer failure.");
    is_oled_initialized = false;
    are_proximity_sensors_initialized = false;
    is_accelerometer_initialized = false;
    are_voltage_current_sensors_initialized = false;
  }
  // End of I2C object creation and initialization block


  // Initialize Motor Control Pins (these are not I2C, so they can be uncommented independently)
  Serial.println("SETUP: Attempting to initialize BLDC Motor Driver...");
  if (!init_bldc_motor_driver()) {
    Serial.println("SETUP: Error: BLDC Motor Driver failed to initialize!");
    is_bldc_motor_driver_initialized = false;
    system_ready_critical = false;
  } else {
    is_bldc_motor_driver_initialized = true;
    Serial.println("SETUP: BLDC Motor Driver initialized successfully.");
  }

  Serial.println("SETUP: Attempting to initialize L298 H-Bridge...");
  if (!init_l298_hbridge()) {
    Serial.println("SETUP: Error: L298 H-Bridge failed to initialize!");
    is_l298_hbridge_initialized = false;
    system_ready_critical = false;
  } else {
    is_l298_hbridge_initialized = true;
    Serial.println("SETUP: L298 H-Bridge initialized successfully.");
  }

  // Initialize Hall Sensors (with interrupts)
  Serial.println("SETUP: Attempting to initialize Hall Sensors...");
  if (!init_hall_sensors()) {
    Serial.println("SETUP: Error: Hall Sensors failed to initialize! RPM calculation may be inaccurate.");
    are_hall_sensors_initialized = false;
  } else {
    are_hall_sensors_initialized = true;
    Serial.println("SETUP: Hall Sensors initialized successfully.");
  }
  
  // Initialize Web Server functionality (often independent of other hardware)
  Serial.println("SETUP: Setting up web server...");
  setup_web_server(); // Web server setup doesn't return bool, assumes success or handles internally.
  Serial.println("SETUP: Web server setup complete.");


  if (system_ready_critical) {
    Serial.println("SETUP: All essential hardware initialized successfully!");
  } else {
    Serial.println("SETUP: WARNING: Some critical hardware components failed to initialize. System may not function correctly.");
  }

  Serial.println("--- Setup complete. Starting main loop. ---");
}

// --- Loop Function ---
void loop() {
  // Collect all sensor data (this function should check internally if sensors are active)
  collect_all_sensor_data();

  // Display data on OLED (this function should check internally if OLED is active)
  display_on_oled();

  // Handle web clients
  handle_web_clients();
}
