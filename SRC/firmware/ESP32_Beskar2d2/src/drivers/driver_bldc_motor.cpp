#include <Arduino.h>
#include "common.h"

bool init_bldc_motor_driver() { // MODIFIED to return bool
  Serial.print("BLDC_INIT: Initializing BLDC Motor Driver Pins...");
  pinMode(BLDC_PWM_PIN, OUTPUT);
  pinMode(BLDC_DIR_PIN, OUTPUT);
  pinMode(BLDC_BRAKE_PIN, OUTPUT);
  pinMode(BLDC_STOP_PIN, OUTPUT);

  // Configure PWM for BLDC speed control
  ledcSetup(BLDC_PWM_CHANNEL, PWM_FREQ, PWM_RESOLUTION);
  ledcAttachPin(BLDC_PWM_PIN, BLDC_PWM_CHANNEL);

  // Ensure motor is stopped and disabled initially
  disable_bldc_motor();
  release_bldc_brake(); // Ensure brake is off
  set_bldc_speed(0);   // Set speed to 0
  Serial.println("Done.");
  return true; // Assume success for pin initialization
}

void set_bldc_speed(int speed) { // speed 0-255
  ledcWrite(BLDC_PWM_CHANNEL, speed);
  // Serial.print("BLDC Speed set to: "); Serial.println(speed); // Commented out for less verbose output
}

void set_bldc_direction(bool forward) { // true for forward, false for reverse
  // The RioRand driver's DIR pin is active low:
  // Apply logic 0 (LOW) for one direction, logic 1 (HIGH) or floating for default direction.
  digitalWrite(BLDC_DIR_PIN, forward ? HIGH : LOW); // Assuming HIGH is default direction
  // Serial.print("BLDC Direction set to: "); Serial.println(forward ? "Forward" : "Reverse"); // Commented out
}

void apply_bldc_brake() {
  // The RioRand driver's BRAKE pin is active high:
  // Apply logic 1 (HIGH) to apply brake, logic 0 (LOW) or floating to disconnect.
  digitalWrite(BLDC_BRAKE_PIN, HIGH);
  Serial.println("BLDC Brake applied.");
}

void release_bldc_brake() {
  digitalWrite(BLDC_BRAKE_PIN, LOW);
  Serial.println("BLDC Brake released.");
}

void enable_bldc_motor() {
  digitalWrite(BLDC_STOP_PIN, HIGH); // Assuming HIGH enables the motor
  Serial.println("BLDC Motor Enabled.");
}

void disable_bldc_motor() {
  digitalWrite(BLDC_STOP_PIN, LOW); // Assuming LOW disables/stops the motor
  Serial.println("BLDC Motor Disabled.");
}
