#ifndef COMMON_H
#define COMMON_H

#include <Arduino.h> // For basic Arduino types like bool, int, float, etc.
#include "TCA9548A.h" // Include YOUR TCA9548A library header
#include "Adafruit_INA219.h" // Include YOUR Adafruit_INA219 library header
#include <Adafruit_MPU6050.h> // Include for MPU6050 ranges/bandwidth
#include <Adafruit_Sensor.h> // Required by Adafruit_MPU6050
#include <Adafruit_SSD1306.h> // MODIFIED: Include for Adafruit_SSD1306 OLED display

// --- ESP32 Pin Definitions ---
// I2C Pins (Main Bus to TCA9548A)
#define I2C_SDA_PIN 21
#define I2C_SCL_PIN 22 // (standard I/O pin for SCL)

// BLDC Motor Driver (RioRand ZS-Z11H) Control Pins
#define BLDC_PWM_PIN    13 // Speed control (connects to 'P' pad)
#define BLDC_DIR_PIN    25 // Direction control (connects to 'DIR' terminal)
#define BLDC_BRAKE_PIN  26 // Brake control (connects to 'BRAKE' terminal)
#define BLDC_STOP_PIN   27 // Enable/Stop control (connects to 'STOP' terminal)

// L298 H-Bridge Control Pins (for two motors)
// Motor 1
#define L298_IN1_PIN    12 // Motor 1 Direction Input 1
#define L298_IN2_PIN    14 // Motor 1 Direction Input 2
#define L298_ENA_PIN    23 // Motor 1 Enable (PWM for speed control)

// Motor 2 (Example pins, adjust as needed)
#define L298_IN3_PIN    32 // Motor 2 Direction Input 1
#define L298_IN4_PIN    33 // Motor 2 Direction Input 2
#define L298_ENB_PIN    15 // Motor 2 Enable (PWM for speed control)

// Hall Sensor Pins (for BLDC motor feedback)
#define HALL_A_PIN      36 // GPIO36 (VP) - ADC1_CHANNEL0
#define HALL_B_PIN      39 // GPIO39 (VN) - ADC1_CHANNEL3
#define HALL_C_PIN      34 // GPIO34 (P_SENSE) - ADC1_CHANNEL6

// PWM Settings for ESP32's LEDC peripheral
#define PWM_FREQ 5000     // 5 kHz frequency
#define PWM_RESOLUTION 8  // 8-bit resolution (0-255)

// PWM Channels (unique for each output)
#define BLDC_PWM_CHANNEL 0
#define L298_M1_CHANNEL 1
#define L298_M2_CHANNEL 2

// --- I2C Device Addresses ---
#define TCA9548A_I2C_ADDRESS 0x70 // Default I2C address for TCA9548A multiplexer
#define OLED_I2C_ADDRESS     0x3C // Common I2C address for SSD1306 OLED displays
#define MPU6050_I2C_ADDRESS  0x68 // Common I2C address for MPU6050 (AD0 low)
// INA219 addresses can be 0x40, 0x41, 0x44, 0x45 depending on A0/A1 jumpers
#define INA219_HBRIDGE1_I2C_ADDRESS 0x40
#define INA219_HBRIDGE2_I2C_ADDRESS 0x41
#define INA219_BLDC_POWER_I2C_ADDRESS 0x40 // Assuming this is on a different multiplexer channel than HBRIDGE1

// --- OLED Specific Definitions (for Adafruit_SSD1306) ---
#define SCREEN_WIDTH 128 // OLED display width, in pixels
#define SCREEN_HEIGHT 64 // OLED display height, in pixels
#define OLED_RESET_PIN -1 // Reset pin # (or -1 if sharing Arduino reset pin) - No dedicated reset pin

// --- TCA9548A Multiplexer Channel Definitions ---
#define MUX_CHANNEL_OLED              0 // Channel 1
#define MUX_CHANNEL_FRONT_PROXIMITY   1 // Channel 2
#define MUX_CHANNEL_REAR_PROXIMITY    2 // Channel 3
#define MUX_CHANNEL_ACCELEROMETER     3 // Channel 4
#define MUX_CHANNEL_HBRIDGE_INA219S   6 // Channel 7 (for both INA219_HBRIDGE1 and INA219_HBRIDGE2)
#define MUX_CHANNEL_BLDC_INA219       7 // Channel 8 (for BLDC power monitor)
#define MUX_CHANNEL_DEFAULT_OR_NONE   7 // A default channel to switch to after use, or just close all


// --- Debugging and Logging ---
#define DEBUG_PRINT_INTERVAL_MS 5000 // Print "Skipping reads" messages every 5 seconds
#define IS_I2C_SCANNER_ENABLED true // Set to true to enable I2C scanner, false to disable


// --- Data Structure for Sensor Readings ---
// This struct will hold all collected sensor data
struct SensorData {
  float frontProximityCm;
  float rearProximityCm;
  float accelX, accelY, accelZ;
  float gyroX, gyroY, gyroZ;
  float temperature; // MPU6050 internal temperature
  float hbridge1Voltage, hbridge1Current;
  float hbridge2Voltage, hbridge2Current;
  float bldcVoltage, bldcCurrent;
  float power24vVoltage, power24vCurrent; // ADDED: For 24V power supply
  int hall_state_a, hall_state_b, hall_state_c; // Raw Hall sensor states
  float bldc_rpm;
};

extern SensorData currentSensorData; // Declare a global instance

// --- Global Flags for Hardware Initialization Status (extern declarations) ---
extern bool is_i2c_multiplexer_initialized;
extern bool is_oled_initialized;
extern bool are_proximity_sensors_initialized;
extern bool is_accelerometer_initialized;
extern bool are_voltage_current_sensors_initialized;
extern bool is_bldc_motor_driver_initialized;
extern bool is_l298_hbridge_initialized;
extern bool are_hall_sensors_initialized;

// --- Global Calibration Offsets for MPU6050 (extern declarations) ---
extern float accelOffsetX, accelOffsetY, accelOffsetZ; // Declared extern, defined in sensor_accelerometer.cpp
extern float gyroOffsetX, gyroOffsetY, gyroOffsetZ;   // Declared extern, defined in sensor_accelerometer.cpp
#define CALIBRATION_SAMPLES 200 // Number of samples to take for calibration


// --- Function Prototypes for Initialization and Control ---

// I2C Multiplexer
extern TCA9548A *tca; // MODIFIED: Declared as extern pointer
bool init_i2c_multiplexer(); // MODIFIED to return bool

// OLED Display
extern Adafruit_SSD1306 *display; // MODIFIED: Declared as extern Adafruit_SSD1306 pointer
bool init_oled_display(); // MODIFIED to return bool
void display_on_oled();

// Proximity Sensors
bool init_proximity_sensors(); // MODIFIED to return bool
float read_front_proximity();
float read_rear_proximity();

// Accelerometer
extern Adafruit_MPU6050 *mpu; // MODIFIED to extern pointer
bool init_accelerometer(); // MODIFIED to return bool
void read_accelerometer(float &accX, float &accY, float &accZ, float &gyX, float &gyY, float &gyZ, float &temp);
void calibrate_accelerometer_gyro(); // NEW: Prototype for calibration function

// Voltage/Current Sensors
extern Adafruit_INA219 *ina219_hbridge_1; // MODIFIED to extern pointer
extern Adafruit_INA219 *ina219_hbridge_2; // MODIFIED to extern pointer
extern Adafruit_INA219 *ina219_bldc_power; // MODIFIED to extern pointer
bool init_voltage_current_sensors(); // MODIFIED to return bool
void read_ina219_data(Adafruit_INA219 &ina, float &voltage, float &current);

// BLDC Motor Driver
bool init_bldc_motor_driver(); // MODIFIED to return bool
void set_bldc_speed(int speed); // 0-255
void set_bldc_direction(bool forward); // true for forward, false for reverse
void apply_bldc_brake();
void release_bldc_brake();
void enable_bldc_motor();
void disable_bldc_motor();

// Hall Sensors
bool init_hall_sensors(); // MODIFIED to return bool
void read_hall_states();
void calculate_bldc_rpm();

// Prototypes for Hall Sensor Interrupt Service Routines (ISRs)
void IRAM_ATTR handleHallAInterrupt();
void IRAM_ATTR handleHallBInterrupt();
void IRAM_ATTR handleHallCInterrupt();

// L298 H-Bridge Driver
bool init_l298_hbridge(); // MODIFIED to return bool
void set_l298_motor1(int speed, bool forward); // 0-255
void set_l298_motor2(int speed, bool forward); // 0-255

// Data Collation
void collect_all_sensor_data();

// Web Server Functionality
void setup_web_server();
void handle_web_clients();

// I2C Scanner for MUX channels
extern void i2c_scanner_mux_channel(uint8_t channel); // Declared extern, defined in driver_multiplexor.cpp


#endif // COMMON_H
