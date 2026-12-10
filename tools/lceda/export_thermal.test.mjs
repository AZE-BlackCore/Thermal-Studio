import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const sourcePath = new URL('./export_thermal.js', import.meta.url);
const source = await readFile(sourcePath, 'utf8');
const AsyncFunction = Object.getPrototypeOf(async () => {}).constructor;

function mockEda() {
	const outline = [
		[0, 0],
		[2362.2, 0],
		[2362.2, 1574.8],
		[0, 1574.8],
		[0, 0],
	];
	const component = (ref, x, y, rotation) => ({
		getState_Designator: () => ref,
		getState_Footprint: () => ({ name: 'QFN', uuid: `fp-${ref}`, libraryUuid: 'lib' }),
		getState_X: () => x,
		getState_Y: () => y,
		getState_Rotation: () => rotation,
		getState_Layer: () => 1,
		getState_OtherProperty: () => ({ Value: 'MCU', Power: '2W', 'Tj Max': '125C' }),
		getState_Model3D: () => ({ name: 'QFN_L8.0-W8.0-H0.9' }),
	});
	return {
		dmt_Project: { getCurrentProjectInfo: async () => ({ friendlyName: 'Demo', name: 'demo' }) },
		dmt_Board: {
			getCurrentBoardInfo: async () => ({ name: 'Board1', pcb: { uuid: 'pcb-1' } }),
			getAllBoardsInfo: async () => [
				{ pcb: { uuid: 'pcb-1' }, schematic: { page: [{ uuid: 'page-1' }] } },
			],
		},
		dmt_EditorControl: {
			openDocument: async () => 'tab-1',
			waitForDocumentReady: async () => true,
		},
		sys_Environment: { getEditorCurrentVersion: () => '4.1.120' },
		sch_ManufactureData: {
			getNetlistFile: async () => ({
				text: async () => '\r\n(\r\nVCC\r\nU1-1 QFN-1 Power\r\n)\r\n',
			}),
			getBomFile: async () => ({
				text: async () => 'Designator\tComment\tFootprint\nU1\tMCU\tQFN\n',
			}),
		},
		pcb_PrimitivePolyline: {
			getAll: async () => [
				{
					getState_Layer: () => 11,
					getState_Polygon: () => ({
						discretize: async () => outline.map(([x, y]) => ({ x, y })),
					}),
				},
			],
		},
		pcb_PrimitiveLine: { getAll: async () => [] },
		pcb_PrimitiveComponent: {
			getAll: async () => [component('U1', 1000, 800, 0), component('U2', 1800, 900, 90)],
		},
		lib_Footprint: {
			getGeometry: async () => ({
				bodyBBox: { minX: -157.5, minY: -157.5, maxX: 157.5, maxY: 157.5 },
			}),
		},
		pcb_Layer: {
			getStackup: async () => ({
				unit: 'mm',
				totalThickness: 1.6,
				layers: [
					{ zIndex: 0, layerName: 'L1', kind: 'copper', thickness: 0.035 },
					{ zIndex: 1, layerName: 'core', kind: 'dielectric', thickness: 1.46, material: 'FR-4' },
					{ zIndex: 2, layerName: 'L2', kind: 'copper', thickness: 0.035 },
					{ zIndex: 3, layerName: 'L3', kind: 'copper', thickness: 0.035 },
					{ zIndex: 4, layerName: 'L4', kind: 'copper', thickness: 0.035 },
				],
			}),
		},
		pcb_ManufactureData: {
			getPcbInfoFile: async () => ({
				text: async () =>
					'L1 copper area 70.0%\nL2 copper area 60.0%\nL3 copper area 60.0%\nL4 copper area 70.0%\n',
			}),
		},
	};
}

test('exports the documented thermal-eda contract from the public CLI API', async () => {
	const run = new AsyncFunction('eda', '__CLI__', source);
	const out = await run(mockEda(), undefined);

	assert.equal(out.schema, 'thermal-eda/export/v1');
	assert.equal(out.source.tool, 'lceda-pro');
	assert.equal(out.board.copper_layers, 4);
	assert.deepEqual(out.board.copper_coverage.map((v) => Number(v.toFixed(2))), [0.7, 0.6, 0.6, 0.7]);
	assert.ok(Math.abs(out.board.thickness_mm - 1.6) < 1e-9);
	assert.ok(Math.abs(out.board.outline_mm[1][0] - 60) < 0.01);
	assert.ok(Math.abs(out.board.outline_mm[2][1] - 40) < 0.01);
	assert.equal(out.components.length, 2);
	assert.equal(out.components[0].power_w, 2);
	assert.equal(out.components[0].t_limit_c, 125);
	assert.ok(Math.abs(out.components[0].w_mm - 8) < 0.01);
	assert.equal(out.components[1].rotation_deg, 90);
	assert.equal(out.schematic.nets.length, 1);
	assert.equal(out.schematic.nets[0].name, 'VCC');
	assert.equal(out.schematic.nets[0].pins[0].ref, 'U1');
	assert.equal(out.schematic.bom.length, 1);
	assert.equal(out.components[0].attrs.Value, 'MCU');
})
