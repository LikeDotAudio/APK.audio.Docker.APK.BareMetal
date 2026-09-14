// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
const fs = require('fs');

function generateSpiceNetlist() {
    let netlist = [];

    // Header & Models
    netlist.push("* -------------------------------------------------------------");
    netlist.push("* Auto-Generated Full A/V Matrix & Patch Point Netlist");
    netlist.push("* -------------------------------------------------------------");
    netlist.push(".model MatrixSW SW(Ron=0.1 Roff=1Gig Vt=2.5 Vh=0.5)");
    netlist.push("");
    netlist.push(".SUBCKT CROSSPOINT in out ctrl");
    netlist.push("S1 in out ctrl 0 MatrixSW");
    netlist.push(".ENDS");
    netlist.push("");

    // --- 30x30 VIDEO MATRIX SUBCIRCUIT GENERATOR ---
    netlist.push("* --- 30x30 VIDEO MATRIX SUBCIRCUIT ---");
    // Dynamically build pin list: 30 inputs, 30 outputs, 900 control signals
    let vidInputs = Array.from({length: 30}, (_, i) => `in${i+1}`).join(' ');
    let vidOutputs = Array.from({length: 30}, (_, i) => `out${i+1}`).join(' ');
    let vidCtrls = [];
    for (let r = 1; r <= 30; r++) {
        for (let c = 1; c <= 30; c++) {
            vidCtrls.push(`c${r}_${c}`);
        }
    }
    netlist.push(`.SUBCKT VID_MATRIX_30x30 ${vidInputs} ${vidOutputs} ${vidCtrls.join(' ')}`);

    // Generate all 900 crosspoint switches
    let vCtrlIdx = 0;
    for (let r = 1; r <= 30; r++) {
        for (let c = 1; c <= 30; c++) {
            netlist.push(`X_SW_${r}_${c} in${r} out${c} ${vidCtrls[vCtrlIdx++]} CROSSPOINT`);
        }
    }
    netlist.push(".ENDS");
    netlist.push("");

    // --- 100x100 AUDIO MATRIX SUBCIRCUIT GENERATOR ---
    netlist.push("* --- 100x100 AUDIO MATRIX SUBCIRCUIT ---");
    let audInputs = Array.from({length: 100}, (_, i) => `ain${i+1}`).join(' ');
    let audOutputs = Array.from({length: 100}, (_, i) => `aout${i+1}`).join(' ');
    let audCtrls = [];
    for (let r = 1; r <= 100; r++) {
        for (let c = 1; c <= 100; c++) {
            audCtrls.push(`ac${r}_${c}`);
        }
    }
    netlist.push(`.SUBCKT AUD_MATRIX_100x100 ${audInputs} ${audOutputs} ${audCtrls.join(' ')}`);

    // Generate all 10,000 crosspoint switches
    let aCtrlIdx = 0;
    for (let r = 1; r <= 100; r++) {
        for (let c = 1; c <= 100; c++) {
            netlist.push(`X_ASW_${r}_${c} ain${r} aout${c} ${audCtrls[aCtrlIdx++]} CROSSPOINT`);
        }
    }
    netlist.push(".ENDS");
    netlist.push("");

    // --- SIGNAL SOURCES ---
    netlist.push("* --- SIGNAL SOURCES ---");
    netlist.push("V_CAM1 vid_in_1 0 SINE(0 0.7 6Meg)");
    netlist.push("V_CAM2 vid_in_2 0 PWL(0 0 1u 0.7 2u 0)");
    netlist.push("V_MIC1 aud_in_1 0 SINE(0 1 1k)");
    netlist.push("V_MIC2 aud_in_2 0 SINE(0 1 400)");
    netlist.push("");

    // --- PATCH POINT INSTANCES ---
    netlist.push("* --- INSTANCES & PATCH POINTS ---");
    
    // Stage 1: 30x30 Video (Inputs 1-30, Outputs 30 Patch Points)
    let stage1Ins = Array.from({length: 30}, (_, i) => i === 0 ? 'vid_in_1' : (i === 1 ? 'vid_in_2' : `vid_unused_in_${i+1}`)).join(' ');
    let stage1Outs = Array.from({length: 30}, (_, i) => `V_PATCH_${i+1}`).join(' ');
    let stage1Ctrls = [];
    for (let r = 1; r <= 30; r++) {
        for (let c = 1; c <= 30; c++) {
            stage1Ctrls.push(`v1_ctrl_${r}_${c}`);
        }
    }
    netlist.push(`X_VID_STAGE_1 ${stage1Ins} ${stage1Outs} \n+ ${stage1Ctrls.join(' ')} VID_MATRIX_30x30`);
    netlist.push("");

    // Stage 2: Second 30x30 Video (Takes Patch Points from Stage 1)
    let stage2Outs = Array.from({length: 30}, (_, i) => i === 1 ? 'vid_final_2' : `vid_final_${i+1}`).join(' ');
    let stage2Ctrls = [];
    for (let r = 1; r <= 30; r++) {
        for (let c = 1; c <= 30; c++) {
            stage2Ctrls.push(`v2_ctrl_${r}_${c}`);
        }
    }
    netlist.push(`X_VID_STAGE_2 ${stage1Outs} ${stage2Outs} \n+ ${stage2Ctrls.join(' ')} VID_MATRIX_30x30`);
    netlist.push("");

    // Stage 3: 100x100 Audio Matrix
    let audStageIns = Array.from({length: 100}, (_, i) => i === 0 ? 'aud_in_1' : (i === 1 ? 'aud_in_2' : `aud_unused_in_${i+1}`)).join(' ');
    let audStageOuts = Array.from({length: 100}, (_, i) => `A_PATCH_${i+1}`).join(' ');
    let audStageCtrls = [];
    for (let r = 1; r <= 100; r++) {
        for (let c = 1; c <= 100; c++) {
            audStageCtrls.push(`a_ctrl_${r}_${c}`);
        }
    }
    netlist.push(`X_AUD_STAGE ${audStageIns} ${audStageOuts} \n+ ${audStageCtrls.join(' ')} AUD_MATRIX_100x100`);
    netlist.push("");

    // --- CONTROL SIGNALS (Defaulting unrouted to 0V) ---
    netlist.push("* --- CONTROL SIGNALS ---");
    // Route Cam1 -> V_PATCH_1 (Stage 1, row 1, col 1)
    netlist.push("V_ROUTE_V11_11 v1_ctrl_1_1 0 DC 5V");
    // Route V_PATCH_1 -> vid_final_2 (Stage 2, row 1, col 2)
    netlist.push("V_ROUTE_V21_12 v2_ctrl_1_2 0 DC 5V");
    // Route Mic1 -> A_PATCH_1 (Audio Stage, row 1, col 1)
    netlist.push("V_ROUTE_A11_11 a_ctrl_1_1 0 DC 5V");

    netlist.push("");
    netlist.push(".tran 10n 1m");
    netlist.push(".end");

    return netlist.join('\n');
}

fs.writeFileSync('full_matrix_sim.cir', generateSpiceNetlist());
console.log("Successfully generated full matrix netlist: full_matrix_sim.cir");