#include <Arduino.h>
#include "common.h"

bool init_l298_hbridge() { // MODIFIED to return bool
  Serial.print("L298_INIT: Initializing L298 H-Bridge Pins...");
  pinMode(L298_IN1_PIN, OUTPUT);
  pinMode(L298_IN2_PIN, OUTPUT);
  pinMode(L298_ENA_PIN, OUTPUT);
  pinMode(L298_IN3_PIN, OUTPUT);
  pinMode(L298_IN4_PIN, OUTPUT);
  pinMode(L298_ENB_PIN, OUTPUT);

  // Configure PWM for L298 ENA/ENB pins
  ledcSetup(L298_M1_CHANNEL, PWM_FREQ, PWM_RESOLUTION);
  ledcAttachPin(L298_ENA_PIN, L298_M1_CHANNEL);
  ledcSetup(L298_M2_CHANNEL, PWM_FREQ, PWM_RESOLUTION);
  ledcAttachPin(L298_ENB_PIN, L298_M2_CHANNEL);

  // Ensure motors are stopped initially
  set_l298_motor1(0, true);
  set_l298_motor2(0, true);
  Serial.println("Done.");
  return true; // Assume success for pin initialization
}

void set_l298_motor1(int speed, bool forward) { // speed 0-255
  // Set direction pins
  if (forward) {
    digitalWrite(L298_IN1_PIN, HIGH);
    digitalWrite(L298_IN2_PIN, LOW);
  } else {
    digitalWrite(L298_IN1_PIN, LOW);
    digitalWrite(L298_IN2_PIN, HIGH);
  }
  // Set speed (PWM)
  ledcWrite(L298_M1_CHANNEL, speed);
}

void set_l298_motor2(int speed, bool forward) { // speed 0-255
  // Set direction pins
  if (forward) {
    digitalWrite(L298_IN3_PIN, HIGH);
    digitalWrite(L298_IN4_PIN, LOW);
  } else {
    digitalWrite(L298_IN3_PIN, LOW);
    digitalWrite(L298_IN4_PIN, HIGH);
  }
  // Set speed (PWM)
  ledcWrite(L298_M2_CHANNEL, speed);
}
