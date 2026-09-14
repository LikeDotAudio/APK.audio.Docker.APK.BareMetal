// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
import { WebSocketServer, WebSocket } from 'ws';
import { spawn } from 'child_process';
import * as fs from 'fs';
import * as readline from 'readline';

const wss = new WebSocketServer({ port: 8080 });
console.log("WebSocket Server running on ws://localhost:8080");

wss.on('connection', (ws: WebSocket) => {
    console.log("UI Connected.");

    ws.on('message', (message: string) => {
        const payload = JSON.parse(message);

        if (payload.action === 'update_routes') {
            console.log("Received new routing table:", payload.routes);
            
            // 1. Generate the new SPICE file based on active routes
            generateSpiceFile(payload.routes);

            // 2. Run ngspice in batch mode
            runSimulationAndStream(ws);
        }
    });
});

function generateSpiceFile(activeRoutes: string[]) {
    // This is a simplified version of our generator. 
    // It assumes you have a base file and we just append the control signals.
    let spice = `* Dynamic Matrix Simulation\n`;
    
    // (Pretend we append the .SUBCKT matrix definitions and sources here)
    // ... 
    
    spice += `* Routing Control Voltages\n`;
    // Set active routes to 5V (ON)
    activeRoutes.forEach(route => {
        spice += `.ic V(${route})=5V\n`;
    });
    
    spice += `.tran 10n 1m\n`;
    // We want to visualize the input and the final destination
    spice += `.print tran V(vid_in_1) V(vid_final_2)\n`;
    spice += `.end\n`;

    fs.writeFileSync('Dynamic_Matrix.cir', spice);
}

function runSimulationAndStream(ws: WebSocket) {
    const ngspice = spawn('ngspice', ['-b', 'Dynamic_Matrix.cir']);
    const rl = readline.createInterface({ input: ngspice.stdout });

    let isDataSection = false;
    let headers: string[] = [];
    let plotData: any[] = [];

    rl.on('line', (line) => {
        const trimmed = line.trim();
        
        // Parse the SPICE output table
        if (trimmed.startsWith('Index') && trimmed.includes('time')) {
            headers = trimmed.split(/\s+/);
            return;
        }
        if (headers.length > 0 && trimmed.startsWith('---')) {
            isDataSection = true;
            return;
        }
        if (isDataSection && trimmed === '') {
            isDataSection = false;
            return;
        }

        if (isDataSection) {
            const values = trimmed.split(/\s+/);
            if (values.length === headers.length) {
                const dataPoint: any = {};
                for (let j = 1; j < headers.length; j++) {
                    dataPoint[headers[j]] = parseFloat(values[j]);
                }
                plotData.push(dataPoint);
            }
        }
    });

    ngspice.on('close', () => {
        // 3. Send the parsed waveform data back to the UI Visualizer
        ws.send(JSON.stringify({ 
            action: 'chart_data', 
            data: plotData 
        }));
        console.log("Simulation complete. Data sent to UI.");
    });
}