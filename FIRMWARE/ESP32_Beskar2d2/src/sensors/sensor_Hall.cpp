#include <Arduino.h>
#include "common.h"

// Extern declarations for global variables (defined in main.ino)
extern volatile int hallStateA;
extern volatile int hallStateB;
extern volatile int hallStateC;
extern volatile unsigned long lastHallChangeTime;
extern volatile long hallChangeCount;
extern float bldcRPM;
extern SensorData currentSensorData; // To update currentSensorData.hall_state_x and bldc_rpm

// --- Hall Sensor Reading Functions ---
bool init_hall_sensors() { // MODIFIED to return bool
  Serial.print("Initializing BLDC Hall Sensor Pins...");
  pinMode(HALL_A_PIN, INPUT_PULLUP); // Use pullup as Hall sensors often have open-collector outputs
  pinMode(HALL_B_PIN, INPUT_PULLUP);
  pinMode(HALL_C_PIN, INPUT_PULLUP);

  // Attach interrupts to monitor state changes
  // Ensure the ISR functions (handleHallAInterrupt, etc.) are defined in main.cpp or accessible
  attachInterrupt(digitalPinToInterrupt(HALL_A_PIN), handleHallAInterrupt, CHANGE);
  attachInterrupt(digitalPinToInterrupt(HALL_B_PIN), handleHallBInterrupt, CHANGE);
  attachInterrupt(digitalPinToInterrupt(HALL_C_PIN), handleHallCInterrupt, CHANGE);
  Serial.println("Done. Interrupts attached.");
  return true; // Assume success for pin initialization and interrupt attachment
}

void read_hall_states() {
  // Read current states (can also be done in ISRs if needed, but for display, direct read is fine)
  currentSensorData.hall_state_a = digitalRead(HALL_A_PIN);
  currentSensorData.hall_state_b = digitalRead(HALL_B_PIN);
  currentSensorData.hall_state_c = digitalRead(HALL_C_PIN);
}

void calculate_bldc_rpm() {
  // This is a simplified conceptual RPM calculation.
  // A robust RPM calculation from 3 Hall sensors involves tracking a full electrical cycle
  // (6 state changes) and measuring the time for that cycle.
  // For a hoverboard motor, the documentation states 90 state changes per wheel rotation.
  // RPM = (hallChangeCount / 90) / (time_in_minutes_since_last_reset)
  // For this demo, we'll just use a dummy value or a very basic calculation.
  // In a real application, you'd use a timer to count changes over a fixed period.

  static unsigned long prevMillisRPM = 0;
  static long prevHallCount = 0;
  unsigned long currentMillis = millis();

  if (currentMillis - prevMillisRPM >= 1000) { // Update RPM every 1 second
    float deltaHallCount = hallChangeCount - prevHallCount;
    float deltaTimeSec = (currentMillis - prevMillisRPM) / 1000.0;

    if (deltaTimeSec > 0) {
      // Assuming 90 state changes per mechanical revolution (from documentation)
      // RPM = (changes_per_second / 90) * 60
      bldcRPM = (deltaHallCount / 90.0) / (deltaTimeSec / 60.0);
      currentSensorData.bldc_rpm = bldcRPM; // Update sensor data struct
    } else {
      bldcRPM = 0.0;
      currentSensorData.bldc_rpm = 0.0;
    }
    prevMillisRPM = currentMillis;
    prevHallCount = hallChangeCount;
  }
}