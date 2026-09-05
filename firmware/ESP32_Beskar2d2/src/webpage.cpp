/********
  Rui Santos
  Complete project details at https://RandomNerdTutorials.com/vs-code-platformio-ide-esp32-esp8266-arduino/

  Modified by Gemini for web server functionality, motor control, sensor display, optimized layout,
  grouped IMU data, added API endpoints for parameter setting and actions, included built-in help,
  and added separate graphs for accelerometer, gyroscope, and proximity data with flushing after 60 points
  and numeric x-axis values from 0 to 59.
  This file handles Wi-Fi setup, web server initialization, and HTTP request handling
  for BLDC motor, L298 H-bridge, sensor data, and external API control.
*********/

#include <Arduino.h>
#include <WiFi.h>
#include <WebServer.h>
#include "common.h" // Include your common definitions to access SensorData and motor control functions
#include "secrets.h" // Wi-Fi credentials — gitignored; see include/secrets.h.example

// --- Wi-Fi Configuration ---
// Credentials live in include/secrets.h, which is gitignored. WiFi.begin()
// requires the plain-text password, so it must reach the binary — but it
// must not reach the repository.
const char* ssid = WIFI_SSID;
const char* password = WIFI_PASSWORD;

// Create a WebServer object on port 80
WebServer server(80);

// --- Web Server Request Handlers ---

// Function to generate the HTML content for the root URL ("/")
String get_html_content() {
  String html = R"rawliteral(
<!DOCTYPE html>
<html>
<head>
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>ESP32 Robot Control</title>
    <style>
        body {
            font-family: 'Inter', sans-serif;
            background-color: #f3f4f6;
            padding: 0.5rem;
            margin: 0;
        }
        .container {
            max-width: 100%;
            width: 100%;
            padding: 0 0.5rem;
            box-sizing: border-box;
        }
        .text-2xl { font-size: 1.5rem; line-height: 2rem; }
        .font-bold { font-weight: 700; }
        .text-center { text-align: center; }
        .text-gray-800 { color: #1f2937; }
        .mb-4 { margin-bottom: 1rem; }
        .card {
            background-color: #ffffff;
            box-shadow: 0 4px 6px -1px rgba(0, 0, 0, 0.1), 0 2px 4px -1px rgba(0, 0, 0, 0.06);
            border-radius: 0.375rem;
            padding: 1rem;
            margin-bottom: 1rem;
        }
        .text-lg { font-size: 1.125rem; line-height: 1.75rem; }
        .font-semibold { font-weight: 600; }
        .text-gray-700 { color: #374151; }
        .mb-2 { margin-bottom: 0.5rem; }
        .grid { display: grid; }
        .grid-cols-1 { grid-template-columns: repeat(1, minmax(0, 1fr)); }
        .md\:grid-cols-2 { }
        @media (min-width: 640px) {
            .md\:grid-cols-2 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
        }
        .gap-2 { gap: 0.5rem; }
        .flex { display: flex; }
        .items-center { align-items: center; }
        .space-x-2 > *:not(:first-child) { margin-left: 0.5rem; }
        .btn {
            padding: 0.375rem 0.75rem;
            border-radius: 0.25rem;
            font-weight: 600;
            color: #ffffff;
            transition-property: background-color, border-color, color, fill, stroke, opacity, box-shadow, transform, filter, backdrop-filter;
            transition-duration: 200ms;
            transition-timing-function: cubic-bezier(0.4, 0, 0.2, 1);
            border: none;
            cursor: pointer;
        }
        .btn-blue { background-color: #3b82f6; }
        .btn-blue:hover { background-color: #2563eb; }
        .btn-blue.active { background-color: #1e40af; }
        .btn-red { background-color: #ef4444; }
        .btn-red:hover { background-color: #dc2626; }
        .btn-red.active { background-color: #b91c1c; }
        .btn-green { background-color: #10b981; }
        .btn-green:hover { background-color: #059669; }
        .btn-green.active { background-color: #047857; }
        .btn-emergency { background-color: #dc2626; }
        .btn-emergency:hover { background-color: #b91c1c; }
        .block { display: block; }
        .text-sm { font-size: 0.875rem; line-height: 1.25rem; }
        .slider {
            width: 100%;
            height: 0.375rem;
            background-color: #e5e7eb;
            border-radius: 0.25rem;
            -webkit-appearance: none;
            cursor: pointer;
            outline: none;
        }
        .slider::-webkit-slider-thumb {
            -webkit-appearance: none;
            appearance: none;
            width: 1rem;
            height: 1rem;
            border-radius: 50%;
            background: #3b82f6;
            cursor: pointer;
            box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
        }
        .slider::-moz-range-thumb {
            width: 1rem;
            height: 1rem;
            border-radius: 50%;
            background: #3b82f6;
            cursor: pointer;
            box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
        }
        .ml-1 { margin-left: 0.25rem; }
        .text-base { font-size: 1rem; line-height: 1.5rem; }
        .table-auto {
            width: 100%;
            border-collapse: collapse;
        }
        .table-auto th, .table-auto td {
            border: 1px solid #d1d5db;
            padding: 0.25rem 0.5rem;
            text-align: left;
        }
        .table-auto th {
            background-color: #f3f4f6;
        }
        .chart-container {
            position: relative;
            margin: 1rem 0;
            height: 300px;
        }
    </style>
    <script src="https://cdn.jsdelivr.net/npm/chart.js@3.9.1/dist/chart.min.js"></script>
</head>
<body class="bg-gray-100 p-2">
    <div class="container">
        <div class="mb-4 text-center">
            <button id="emergencyStopBtn" class="btn btn-emergency" onclick="emergencyStop()">EMERGENCY STOP</button>
        </div>
        <h1 class="text-2xl font-bold text-center text-gray-800 mb-4">ESP32 Robot Control Panel</h1>

        <!-- General Sensor Data -->
        <div class="card">
            <h2 class="text-lg font-semibold text-gray-700 mb-2">General Sensor Data</h2>
            <h3 class="text-base font-semibold text-gray-700 mb-2">Accelerometer Data</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2">
                <div><strong>Accel X:</strong> <span id="accelX">0.01</span> G</div>
                <div><strong>Accel Y:</strong> <span id="accelY">-0.01</span> G</div>
                <div><strong>Accel Z:</strong> <span id="accelZ">0.00</span> G</div>
            </div>
            <h3 class="text-base font-semibold text-gray-700 mb-2 mt-2">Gyroscope Data</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2">
                <div><strong>Gyro X:</strong> <span id="gyroX">-0.03</span> d/s</div>
                <div><strong>Gyro Y:</strong> <span id="gyroY">0.01</span> d/s</div>
                <div><strong>Gyro Z:</strong> <span id="gyroZ">0.39</span> d/s</div>
            </div>
            <h3 class="text-base font-semibold text-gray-700 mb-2 mt-2">Proximity and Temperature</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2">
                <div><strong>Front Proximity:</strong> <span id="frontProximity">0.0</span> cm</div>
                <div><strong>Rear Proximity:</strong> <span id="rearProximity">0.0</span> cm</div>
                <div><strong>Temperature:</strong> <span id="temperature">0.0</span> °C</div>
            </div>
            <div class="mt-2 text-center">
                <button id="calibrateImuBtn" class="btn btn-blue" onclick="calibrateImu()">Calibrate IMU</button>
            </div>
        </div>

        <!-- Graphs Section -->
        <div class="card">
            <h2 class="text-lg font-semibold text-gray-700 mb-2">Sensor Data Graphs</h2>
            <div class="chart-container">
                <canvas id="accelChart"></canvas>
            </div>
            <div class="chart-container">
                <canvas id="gyroChart"></canvas>
            </div>
            <div class="chart-container">
                <canvas id="proximityChart"></canvas>
            </div>
        </div>

        <!-- BLDC Motor Control -->
        <div class="card">
            <h2 class="text-lg font-semibold text-gray-700 mb-2">BLDC Motor Control</h2>
            <div class="flex items-center space-x-2 mb-2">
                <button id="bldcToggleBtn" class="btn btn-blue" onclick="toggleBldcEnable()">Toggle Enable</button>
                <button id="bldcForwardBtn" class="btn btn-green" onclick="setBldcDirection(true)">Forward</button>
                <button id="bldcReverseBtn" class="btn btn-red" onclick="setBldcDirection(false)">Reverse</button>
                <button id="bldcBrakeBtn" class="btn btn-red" onclick="applyBldcBrake()">Apply Brake</button>
                <button id="bldcReleaseBrakeBtn" class="btn btn-green" onclick="releaseBldcBrake()">Release Brake</button>
            </div>
            <div class="mb-2">
                <label for="bldcSpeed" class="block text-gray-700 text-sm font-bold mb-1">BLDC Speed:</label>
                <input type="range" id="bldcSpeed" min="0" max="255" value="0" class="slider" onchange="setBldcSpeed(this.value)">
                <span id="bldcSpeedValue" class="text-gray-700 ml-1">0</span>
            </div>
            <h3 class="text-base font-semibold text-gray-700 mb-2">BLDC Sensor Data</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2 mb-2">
                <div><strong>Hall A:</strong> <span id="hallA">0</span></div>
                <div><strong>Hall B:</strong> <span id="hallB">0</span></div>
                <div><strong>Hall C:</strong> <span id="hallC">0</span></div>
                <div><strong>BLDC RPM:</strong> <span id="bldcRPM">0</span></div>
            </div>
            <h3 class="text-base font-semibold text-gray-700 mb-2">BLDC Power Data</h3>
            <table class="table-auto">
                <thead>
                    <tr>
                        <th>Voltage (V)</th>
                        <th>Current (A)</th>
                    </tr>
                </thead>
                <tbody>
                    <tr>
                        <td id="bldcVoltage">0.00</td>
                        <td id="bldcCurrent">0.00</td>
                    </tr>
                </tbody>
            </table>
        </div>

        <!-- L298 H-Bridge Control -->
        <div class="card">
            <h2 class="text-lg font-semibold text-gray-700 mb-2">L298 H-Bridge Control</h2>
            <div class="mb-4">
                <h3 class="text-base font-semibold text-gray-700 mb-2">Motor 1</h3>
                <div class="flex items-center space-x-2 mb-2">
                    <button id="m1StopBtn" class="btn btn-blue" onclick="setL298Motor1(0, true)">M1 STOP</button>
                    <button id="m1FwdBtn" class="btn btn-green" onclick="setL298Motor1(1, true)">M1 FWD</button>
                    <button id="m1RevBtn" class="btn btn-red" onclick="setL298Motor1(1, false)">M1 REV</button>
                </div>
                <div class="mb-2">
                    <label for="l298M1Speed" class="block text-gray-700 text-sm font-bold mb-1">Motor 1 Speed:</label>
                    <input type="range" id="l298M1Speed" min="0" max="255" value="0" class="slider" onchange="setL298MotorSpeed(1, this.value)">
                    <span id="l298M1SpeedValue" class="text-gray-700 ml-1">0</span>
                </div>
                <h3 class="text-base font-semibold text-gray-700 mb-2">Motor 1 Power Data</h3>
                <table class="table-auto">
                    <thead>
                        <tr>
                            <th>Voltage (V)</th>
                            <th>Current (A)</th>
                        </tr>
                    </thead>
                    <tbody>
                        <tr>
                            <td id="hbridge1Voltage">0.00</td>
                            <td id="hbridge1Current">0.00</td>
                        </tr>
                    </tbody>
                </table>
            </div>
            <div>
                <h3 class="text-base font-semibold text-gray-700 mb-2">Motor 2</h3>
                <div class="flex items-center space-x-2 mb-2">
                    <button id="m2StopBtn" class="btn btn-blue" onclick="setL298Motor2(0, true)">M2 STOP</button>
                    <button id="m2FwdBtn" class="btn btn-green" onclick="setL298Motor2(1, true)">M2 FWD</button>
                    <button id="m2RevBtn" class="btn btn-red" onclick="setL298Motor2(1, false)">M2 REV</button>
                </div>
                <div class="mb-2">
                    <label for="l298M2Speed" class="block text-gray-700 text-sm font-bold mb-1">Motor 2 Speed:</label>
                    <input type="range" id="l298M2Speed" min="0" max="255" value="0" class="slider" onchange="setL298MotorSpeed(2, this.value)">
                    <span id="l298M2SpeedValue" class="text-gray-700 ml-1">0</span>
                </div>
                <h3 class="text-base font-semibold text-gray-700 mb-2">Motor 2 Power Data</h3>
                <table class="table-auto">
                    <thead>
                        <tr>
                            <th>Voltage (V)</th>
                            <th>Current (A)</th>
                        </tr>
                    </thead>
                    <tbody>
                        <tr>
                            <td id="hbridge2Voltage">0.00</td>
                            <td id="hbridge2Current">0.00</td>
                        </tr>
                    </tbody>
                </table>
            </div>
        </div>

        <!-- API Help Section -->
        <div class="card">
            <h2 class="text-lg font-semibold text-gray-700 mb-2">API Help</h2>
            <p class="text-base text-gray-700 mb-2">Use the following API endpoints to control the unit externally. Replace <code>[IP]</code> with your ESP32's IP address (e.g., 192.168.1.100).</p>
            <h3 class="text-base font-semibold text-gray-700 mb-2">Set Parameters</h3>
            <ul class="text-sm text-gray-700">
                <li><a href="http://[IP]/set_param?type=bldc_speed&value=150" target="_blank">Set BLDC Speed</a> (e.g., <code>/set_param?type=bldc_speed&value=150</code>, range 0-255)</li>
                <li><a href="http://[IP]/set_param?type=l298_m1_speed&value=200" target="_blank">Set L298 Motor 1 Speed</a> (e.g., <code>/set_param?type=l298_m1_speed&value=200</code>, range 0-255)</li>
                <li><a href="http://[IP]/set_param?type=l298_m2_speed&value=200" target="_blank">Set L298 Motor 2 Speed</a> (e.g., <code>/set_param?type=l298_m2_speed&value=200</code>, range 0-255)</li>
            </ul>
            <h3 class="text-base font-semibold text-gray-700 mb-2">Trigger Actions</h3>
            <ul class="text-sm text-gray-700">
                <li><a href="http://[IP]/action?command=emergency_stop" target="_blank">Emergency Stop</a> (<code>/action?command=emergency_stop</code>)</li>
                <li><a href="http://[IP]/action?command=calibrate_imu" target="_blank">Calibrate IMU</a> (<code>/action?command=calibrate_imu</code>)</li>
                <li><a href="http://[IP]/action?command=bldc_enable" target="_blank">Enable BLDC</a> (<code>/action?command=bldc_enable</code>)</li>
                <li><a href="http://[IP]/action?command=bldc_disable" target="_blank">Disable BLDC</a> (<code>/action?command=bldc_disable</code>)</li>
                <li><a href="http://[IP]/action?command=bldc_forward" target="_blank">Set BLDC Forward</a> (<code>/action?command=bldc_forward</code>)</li>
                <li><a href="http://[IP]/action?command=bldc_reverse" target="_blank">Set BLDC Reverse</a> (<code>/action?command=bldc_reverse</code>)</li>
                <li><a href="http://[IP]/action?command=bldc_brake_apply" target="_blank">Apply BLDC Brake</a> (<code>/action?command=bldc_brake_apply</code>)</li>
                <li><a href="http://[IP]/action?command=bldc_brake_release" target="_blank">Release BLDC Brake</a> (<code>/action?command=bldc_brake_release</code>)</li>
                <li><a href="http://[IP]/action?command=l298_m1_stop" target="_blank">Stop L298 Motor 1</a> (<code>/action?command=l298_m1_stop</code>)</li>
                <li><a href="http://[IP]/action?command=l298_m1_forward" target="_blank">Set L298 Motor 1 Forward</a> (<code>/action?command=l298_m1_forward</code>)</li>
                <li><a href="http://[IP]/action?command=l298_m1_reverse" target="_blank">Set L298 Motor 1 Reverse</a> (<code>/action?command=l298_m1_reverse</code>)</li>
                <li><a href="http://[IP]/action?command=l298_m2_stop" target="_blank">Stop L298 Motor 2</a> (<code>/action?command=l298_m2_stop</code>)</li>
                <li><a href="http://[IP]/action?command=l298_m2_forward" target="_blank">Set L298 Motor 2 Forward</a> (<code>/action?command=l298_m2_forward</code>)</li>
                <li><a href="http://[IP]/action?command=l298_m2_reverse" target="_blank">Set L298 Motor 2 Reverse</a> (<code>/action?command=l298_m2_reverse</code>)</li>
            </ul>
            <p class="text-sm text-gray-700">Note: Replace [IP] with the actual IP address shown in the Serial monitor during setup.</p>
        </div>
    </div>

    <script>
        let accelData = { x: [], y: [], z: [], labels: [] };
        let gyroData = { x: [], y: [], z: [], labels: [] };
        let proximityData = { front: [], rear: [], labels: [] };
        let pointIndex = 0;

        const accelCtx = document.getElementById('accelChart').getContext('2d');
        const accelChart = new Chart(accelCtx, {
            type: 'line',
            data: {
                labels: accelData.labels,
                datasets: [
                    { label: 'Accel X (G)', data: accelData.x, borderColor: '#FF6384', fill: false },
                    { label: 'Accel Y (G)', data: accelData.y, borderColor: '#36A2EB', fill: false },
                    { label: 'Accel Z (G)', data: accelData.z, borderColor: '#FFCE56', fill: false }
                ]
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                scales: {
                    x: { title: { display: true, text: 'Sample Index' } },
                    y: { title: { display: true, text: 'Acceleration (G)' } }
                }
            }
        });

        const gyroCtx = document.getElementById('gyroChart').getContext('2d');
        const gyroChart = new Chart(gyroCtx, {
            type: 'line',
            data: {
                labels: gyroData.labels,
                datasets: [
                    { label: 'Gyro X (d/s)', data: gyroData.x, borderColor: '#4BC0C0', fill: false },
                    { label: 'Gyro Y (d/s)', data: gyroData.y, borderColor: '#9966FF', fill: false },
                    { label: 'Gyro Z (d/s)', data: gyroData.z, borderColor: '#FF9F40', fill: false }
                ]
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                scales: {
                    x: { title: { display: true, text: 'Sample Index' } },
                    y: { title: { display: true, text: 'Angular Velocity (d/s)' } }
                }
            }
        });

        const proximityCtx = document.getElementById('proximityChart').getContext('2d');
        const proximityChart = new Chart(proximityCtx, {
            type: 'line',
            data: {
                labels: proximityData.labels,
                datasets: [
                    { label: 'Front Proximity (cm)', data: proximityData.front, borderColor: '#36A2EB', fill: false },
                    { label: 'Rear Proximity (cm)', data: proximityData.rear, borderColor: '#FF6384', fill: false }
                ]
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                scales: {
                    x: { title: { display: true, text: 'Sample Index' } },
                    y: { title: { display: true, text: 'Distance (cm)' } }
                }
            }
        });

        async function fetchSensorData() {
            try {
                const response = await fetch('/sensors');
                const data = await response.json();
                document.getElementById('frontProximity').innerText = data.frontProximityCm.toFixed(1);
                document.getElementById('rearProximity').innerText = data.rearProximityCm.toFixed(1);
                document.getElementById('accelX').innerText = data.accelX.toFixed(2);
                document.getElementById('accelY').innerText = data.accelY.toFixed(2);
                document.getElementById('accelZ').innerText = data.accelZ.toFixed(2);
                document.getElementById('gyroX').innerText = data.gyroX.toFixed(2);
                document.getElementById('gyroY').innerText = data.gyroY.toFixed(2);
                document.getElementById('gyroZ').innerText = data.gyroZ.toFixed(2);
                document.getElementById('temperature').innerText = data.temperature.toFixed(1);
                document.getElementById('hallA').innerText = data.hall_state_a;
                document.getElementById('hallB').innerText = data.hall_state_b;
                document.getElementById('hallC').innerText = data.hall_state_c;
                document.getElementById('bldcRPM').innerText = data.bldc_rpm.toFixed(0);
                document.getElementById('bldcVoltage').innerText = data.bldcVoltage.toFixed(2);
                document.getElementById('bldcCurrent').innerText = data.bldcCurrent.toFixed(2);
                document.getElementById('hbridge1Voltage').innerText = data.hbridge1Voltage.toFixed(2);
                document.getElementById('hbridge1Current').innerText = data.hbridge1Current.toFixed(2);
                document.getElementById('hbridge2Voltage').innerText = data.hbridge2Voltage.toFixed(2);
                document.getElementById('hbridge2Current').innerText = data.hbridge2Current.toFixed(2);

                // Update graph data with incremental x-axis values
                accelData.labels.push(pointIndex);
                accelData.x.push(data.accelX);
                accelData.y.push(data.accelY);
                accelData.z.push(data.accelZ);
                gyroData.labels.push(pointIndex);
                gyroData.x.push(data.gyroX);
                gyroData.y.push(data.gyroY);
                gyroData.z.push(data.gyroZ);
                proximityData.labels.push(pointIndex);
                proximityData.front.push(data.frontProximityCm);
                proximityData.rear.push(data.rearProximityCm);
                pointIndex++;

                // Flush and reset data after 60 points
                if (accelData.x.length >= 60) {
                    accelData.labels = [0];
                    accelData.x = [data.accelX];
                    accelData.y = [data.accelY];
                    accelData.z = [data.accelZ];
                    gyroData.labels = [0];
                    gyroData.x = [data.gyroX];
                    gyroData.y = [data.gyroY];
                    gyroData.z = [data.gyroZ];
                    proximityData.labels = [0];
                    proximityData.front = [data.frontProximityCm];
                    proximityData.rear = [data.rearProximityCm];
                    pointIndex = 1;
                }

                accelChart.data.labels = accelData.labels;
                accelChart.data.datasets[0].data = accelData.x;
                accelChart.data.datasets[1].data = accelData.y;
                accelChart.data.datasets[2].data = accelData.z;
                accelChart.update();

                gyroChart.data.labels = gyroData.labels;
                gyroChart.data.datasets[0].data = gyroData.x;
                gyroChart.data.datasets[1].data = gyroData.y;
                gyroChart.data.datasets[2].data = gyroData.z;
                gyroChart.update();

                proximityChart.data.labels = proximityData.labels;
                proximityChart.data.datasets[0].data = proximityData.front;
                proximityChart.data.datasets[1].data = proximityData.rear;
                proximityChart.update();
            } catch (error) {
                console.error('Error fetching sensor data:', error);
            }
        }

        function toggleButtonActive(buttonId, isActive) {
            const btn = document.getElementById(buttonId);
            if (isActive) {
                btn.classList.add('active');
            } else {
                btn.classList.remove('active');
            }
        }

        function resetButtonStates() {
            toggleButtonActive('bldcToggleBtn', false);
            toggleButtonActive('bldcForwardBtn', false);
            toggleButtonActive('bldcReverseBtn', false);
            toggleButtonActive('bldcBrakeBtn', false);
            toggleButtonActive('bldcReleaseBrakeBtn', false);
            toggleButtonActive('m1StopBtn', true);
            toggleButtonActive('m1FwdBtn', false);
            toggleButtonActive('m1RevBtn', false);
            toggleButtonActive('m2StopBtn', true);
            toggleButtonActive('m2FwdBtn', false);
            toggleButtonActive('m2RevBtn', false);
            document.getElementById('bldcSpeed').value = 0;
            document.getElementById('bldcSpeedValue').innerText = '0';
            document.getElementById('l298M1Speed').value = 0;
            document.getElementById('l298M1SpeedValue').innerText = '0';
            document.getElementById('l298M2Speed').value = 0;
            document.getElementById('l298M2SpeedValue').innerText = '0';
        }

        async function emergencyStop() {
            try {
                await fetch('/emergency_stop');
                console.log('Emergency Stop activated.');
                alert('All motors stopped!');
                resetButtonStates();
                toggleButtonActive('emergencyStopBtn', true);
            } catch (error) {
                console.error('Error during emergency stop:', error);
                alert('Emergency Stop failed! Check console for errors.');
            }
        }

        async function setBldcDirection(forward) {
            const direction = forward ? 'forward' : 'reverse';
            try {
                await fetch(`/bldc?direction=${direction}`);
                console.log(`BLDC direction set to: ${direction}`);
                toggleButtonActive('bldcForwardBtn', forward);
                toggleButtonActive('bldcReverseBtn', !forward);
            } catch (error) {
                console.error('Error setting BLDC direction:', error);
            }
        }

        async function setBldcSpeed(speed) {
            document.getElementById('bldcSpeedValue').innerText = speed;
            try {
                await fetch(`/bldc?speed=${speed}`);
                console.log(`BLDC speed set to: ${speed}`);
            } catch (error) {
                console.error('Error setting BLDC speed:', error);
            }
        }

        async function toggleBldcEnable() {
            try {
                await fetch('/bldc?enable=toggle');
                console.log('BLDC enable toggled.');
                toggleButtonActive('bldcToggleBtn', true);
                setTimeout(() => toggleButtonActive('bldcToggleBtn', false), 500);
            } catch (error) {
                console.error('Error toggling BLDC enable:', error);
            }
        }

        async function applyBldcBrake() {
            try {
                await fetch('/bldc?brake=apply');
                console.log('BLDC brake applied.');
                toggleButtonActive('bldcBrakeBtn', true);
                toggleButtonActive('bldcReleaseBrakeBtn', false);
            } catch (error) {
                console.error('Error applying BLDC brake:', error);
            }
        }

        async function releaseBldcBrake() {
            try {
                await fetch('/bldc?brake=release');
                console.log('BLDC brake released.');
                toggleButtonActive('bldcBrakeBtn', false);
                toggleButtonActive('bldcReleaseBrakeBtn', true);
            } catch (error) {
                console.error('Error releasing BLDC brake:', error);
            }
        }

        async function setL298MotorSpeed(motorNum, speed) {
            document.getElementById(`l298M${motorNum}SpeedValue`).innerText = speed;
            try {
                await fetch(`/l298_m${motorNum}?speed=${speed}`);
                console.log(`L298 Motor ${motorNum} speed set to: ${speed}`);
            } catch (error) {
                console.error(`Error setting L298 Motor ${motorNum} speed:`, error);
            }
        }

        async function setL298Motor1(speed, forward) {
            const direction = forward ? 'forward' : 'reverse';
            try {
                await fetch(`/l298_m1?speed=${speed}&direction=${direction}`);
                console.log(`L298 Motor 1 set to: Speed ${speed}, Direction ${direction}`);
                toggleButtonActive('m1StopBtn', speed === 0);
                toggleButtonActive('m1FwdBtn', forward && speed > 0);
                toggleButtonActive('m1RevBtn', !forward && speed > 0);
            } catch (error) {
                console.error('Error setting L298 Motor 1:', error);
            }
        }

        async function setL298Motor2(speed, forward) {
            const direction = forward ? 'forward' : 'reverse';
            try {
                await fetch(`/l298_m2?speed=${speed}&direction=${direction}`);
                console.log(`L298 Motor 2 set to: Speed ${speed}, Direction ${direction}`);
                toggleButtonActive('m2StopBtn', speed === 0);
                toggleButtonActive('m2FwdBtn', forward && speed > 0);
                toggleButtonActive('m2RevBtn', !forward && speed > 0);
            } catch (error) {
                console.error('Error setting L298 Motor 2:', error);
            }
        }

        async function calibrateImu() {
            try {
                alert("Starting IMU calibration. Please keep the robot still and flat for a few seconds...");
                const response = await fetch('/calibrate_imu');
                const result = await response.text();
                console.log('IMU Calibration:', result);
                alert("IMU Calibration complete! Check serial monitor for details.");
                fetchSensorData();
                toggleButtonActive('calibrateImuBtn', true);
                setTimeout(() => toggleButtonActive('calibrateImuBtn', false), 500);
            } catch (error) {
                console.error('Error during IMU calibration:', error);
                alert("IMU Calibration failed! Check console for errors.");
            }
        }

        setInterval(fetchSensorData, 500);
        fetchSensorData();
    </script>
</body>
</html>
)rawliteral";
  return html;
}

void handleRoot() {
  server.send(200, "text/html", get_html_content());
}

void handleEmergencyStop() {
  Serial.println("WEB_SERVER: Emergency Stop activated.");
  if (is_bldc_motor_driver_initialized) {
    disable_bldc_motor();
    apply_bldc_brake();
  }
  if (is_l298_hbridge_initialized) {
    set_l298_motor1(0, true); // Stop Motor 1
    set_l298_motor2(0, true); // Stop Motor 2
  }
  server.send(200, "text/plain", "Emergency Stop: All motors disabled.");
}

void handleBldcControl() {
  if (server.hasArg("speed")) {
    int speed = server.arg("speed").toInt();
    set_bldc_speed(speed);
  }
  if (server.hasArg("direction")) {
    String direction = server.arg("direction");
    if (direction == "forward") {
      set_bldc_direction(true);
    } else if (direction == "reverse") {
      set_bldc_direction(false);
    }
  }
  if (server.hasArg("enable")) {
    String enable_cmd = server.arg("enable");
    if (enable_cmd == "toggle") {
      enable_bldc_motor();
    }
  }
  if (server.hasArg("brake")) {
    String brake_cmd = server.arg("brake");
    if (brake_cmd == "apply") {
      apply_bldc_brake();
    } else if (brake_cmd == "release") {
      release_bldc_brake();
    }
  }
  server.send(200, "text/plain", "BLDC control updated");
}

void handleL298Motor1Control() {
  int speed = 0;
  bool forward = true;
  if (server.hasArg("speed")) {
    speed = server.arg("speed").toInt();
  }
  if (server.hasArg("direction")) {
    String direction = server.arg("direction");
    if (direction == "reverse") {
      forward = false;
    }
  }
  set_l298_motor1(speed, forward);
  server.send(200, "text/plain", "L298 Motor 1 control updated");
}

void handleL298Motor2Control() {
  int speed = 0;
  bool forward = true;
  if (server.hasArg("speed")) {
    speed = server.arg("speed").toInt();
  }
  if (server.hasArg("direction")) {
    String direction = server.arg("direction");
    if (direction == "reverse") {
      forward = false;
    }
  }
  set_l298_motor2(speed, forward);
  server.send(200, "text/plain", "L298 Motor 2 control updated");
}

void handleSensorData() {
  collect_all_sensor_data();
  String json = "{";
  json += "\"frontProximityCm\":" + String(currentSensorData.frontProximityCm, 1) + ",";
  json += "\"rearProximityCm\":" + String(currentSensorData.rearProximityCm, 1) + ",";
  json += "\"accelX\":" + String(currentSensorData.accelX, 2) + ",";
  json += "\"accelY\":" + String(currentSensorData.accelY, 2) + ",";
  json += "\"accelZ\":" + String(currentSensorData.accelZ, 2) + ",";
  json += "\"gyroX\":" + String(currentSensorData.gyroX, 2) + ",";
  json += "\"gyroY\":" + String(currentSensorData.gyroY, 2) + ",";
  json += "\"gyroZ\":" + String(currentSensorData.gyroZ, 2) + ",";
  json += "\"temperature\":" + String(currentSensorData.temperature, 1) + ",";
  json += "\"hbridge1Voltage\":" + String(currentSensorData.hbridge1Voltage, 2) + ",";
  json += "\"hbridge1Current\":" + String(currentSensorData.hbridge1Current, 2) + ",";
  json += "\"hbridge2Voltage\":" + String(currentSensorData.hbridge2Voltage, 2) + ",";
  json += "\"hbridge2Current\":" + String(currentSensorData.hbridge2Current, 2) + ",";
  json += "\"bldcVoltage\":" + String(currentSensorData.bldcVoltage, 2) + ",";
  json += "\"bldcCurrent\":" + String(currentSensorData.bldcCurrent, 2) + ",";
  json += "\"hall_state_a\":" + String(currentSensorData.hall_state_a) + ",";
  json += "\"hall_state_b\":" + String(currentSensorData.hall_state_b) + ",";
  json += "\"hall_state_c\":" + String(currentSensorData.hall_state_c) + ",";
  json += "\"bldc_rpm\":" + String(currentSensorData.bldc_rpm, 0);
  json += "}";
  server.send(200, "application/json", json);
}

void handleCalibrateImu() {
  Serial.println("WEB_SERVER: Received IMU calibration request.");
  calibrate_accelerometer_gyro();
  server.send(200, "text/plain", "IMU Calibration initiated. Check serial monitor for progress.");
}

void handleSetParam() {
  if (server.hasArg("type") && server.hasArg("value")) {
    String paramType = server.arg("type");
    String value = server.arg("value");
    if (paramType == "bldc_speed" && value.toInt() >= 0 && value.toInt() <= 255) {
      set_bldc_speed(value.toInt());
      server.send(200, "text/plain", "BLDC speed set to " + value);
    } else if (paramType == "l298_m1_speed" && value.toInt() >= 0 && value.toInt() <= 255) {
      set_l298_motor1(value.toInt(), true); // Use set_l298_motor1 instead of set_l298_motor_speed
      server.send(200, "text/plain", "L298 Motor 1 speed set to " + value);
    } else if (paramType == "l298_m2_speed" && value.toInt() >= 0 && value.toInt() <= 255) {
      set_l298_motor2(value.toInt(), true); // Use set_l298_motor2 instead of set_l298_motor_speed
      server.send(200, "text/plain", "L298 Motor 2 speed set to " + value);
    } else {
      server.send(400, "text/plain", "Invalid parameter type or value");
    }
  } else {
    server.send(400, "text/plain", "Missing type or value parameter");
  }
}

void handleAction() {
  if (server.hasArg("command")) {
    String command = server.arg("command");
    if (command == "emergency_stop") {
      handleEmergencyStop();
    } else if (command == "calibrate_imu") {
      handleCalibrateImu();
    } else if (command == "bldc_enable") {
      enable_bldc_motor();
      server.send(200, "text/plain", "BLDC enabled");
    } else if (command == "bldc_disable") {
      disable_bldc_motor();
      server.send(200, "text/plain", "BLDC disabled");
    } else if (command == "bldc_forward") {
      set_bldc_direction(true);
      server.send(200, "text/plain", "BLDC set to forward");
    } else if (command == "bldc_reverse") {
      set_bldc_direction(false);
      server.send(200, "text/plain", "BLDC set to reverse");
    } else if (command == "bldc_brake_apply") {
      apply_bldc_brake();
      server.send(200, "text/plain", "BLDC brake applied");
    } else if (command == "bldc_brake_release") {
      release_bldc_brake();
      server.send(200, "text/plain", "BLDC brake released");
    } else if (command == "l298_m1_stop") {
      set_l298_motor1(0, true);
      server.send(200, "text/plain", "L298 Motor 1 stopped");
    } else if (command == "l298_m1_forward") {
      set_l298_motor1(255, true);
      server.send(200, "text/plain", "L298 Motor 1 set to forward");
    } else if (command == "l298_m1_reverse") {
      set_l298_motor1(255, false);
      server.send(200, "text/plain", "L298 Motor 1 set to reverse");
    } else if (command == "l298_m2_stop") {
      set_l298_motor2(0, true);
      server.send(200, "text/plain", "L298 Motor 2 stopped");
    } else if (command == "l298_m2_forward") {
      set_l298_motor2(255, true);
      server.send(200, "text/plain", "L298 Motor 2 set to forward");
    } else if (command == "l298_m2_reverse") {
      set_l298_motor2(255, false);
      server.send(200, "text/plain", "L298 Motor 2 set to reverse");
    } else {
      server.send(400, "text/plain", "Unknown command");
    }
  } else {
    server.send(400, "text/plain", "Missing command parameter");
  }
}

void handleNotFound() {
  String message = "File Not Found\n\n";
  message += "URI: ";
  message += server.uri();
  message += "\nMethod: ";
  message += (server.method() == HTTP_GET) ? "GET" : "POST";
  message += "\nArguments: ";
  message += server.args();
  message += "\n";
  for (uint8_t i = 0; i < server.args(); i++) {
    message += " " + server.argName(i) + ": " + server.arg(i) + "\n";
  }
  server.send(404, "text/plain", message);
}

void setup_web_server() {
  Serial.print("Connecting to WiFi: ");
  Serial.println(ssid);
  WiFi.begin(ssid, password);
  while (WiFi.status() != WL_CONNECTED) {
    delay(500);
    Serial.print(".");
  }
  Serial.println("");
  Serial.println("WiFi connected.");
  Serial.print("IP Address: ");
  Serial.println(WiFi.localIP());
  Serial.print("Port: ");
  Serial.println(80);

  server.on("/", handleRoot);
  server.on("/emergency_stop", handleEmergencyStop);
  server.on("/bldc", handleBldcControl);
  server.on("/l298_m1", handleL298Motor1Control);
  server.on("/l298_m2", handleL298Motor2Control);
  server.on("/sensors", handleSensorData);
  server.on("/calibrate_imu", handleCalibrateImu);
  server.on("/set_param", handleSetParam);
  server.on("/action", handleAction);
  server.onNotFound(handleNotFound);

  server.begin();
  Serial.println("HTTP server started.");
}

void handle_web_clients() {
  server.handleClient();
}