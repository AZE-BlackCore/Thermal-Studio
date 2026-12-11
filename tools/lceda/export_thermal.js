/*
 * 嘉立创 EDA 专业版 → Thermal Studio 导出脚本
 *
 * 由 CLI 在已打开的编辑器会话内执行，只使用公开扩展 API：
 *   lceda-pro invoke --session <id> --code-file tools/lceda/export_thermal.js
 *
 * 输出契约：thermal-eda/export/v1
 * 坐标统一转为 mm；不直接读写 .eprj3 / .epcb2。
 */
const MIL_TO_MM = 0.0254;
const OUTLINE_LAYER = 11;

const warnings = [];
const toMm = (value) => Number(value) * MIL_TO_MM;

function polygonArea(points) {
	let sum = 0;
	for (let i = 0; i < points.length; i += 1) {
		const a = points[i];
		const b = points[(i + 1) % points.length];
		sum += a[0] * b[1] - b[0] * a[1];
	}
	return Math.abs(sum) * 0.5;
}

function arcPoints(start, end, angleDeg) {
	const theta = Number(angleDeg) * Math.PI / 180;
	if (!Number.isFinite(theta) || Math.abs(theta) < 1e-9) return [end];
	const dx = end[0] - start[0];
	const dy = end[1] - start[1];
	const chord = Math.hypot(dx, dy);
	if (chord < 1e-9) return [end];
	const radius = chord / (2 * Math.sin(Math.abs(theta) / 2));
	const h = (chord / 2) / Math.tan(theta / 2);
	const nx = -dy / chord;
	const ny = dx / chord;
	const center = [(start[0] + end[0]) / 2 + nx * h, (start[1] + end[1]) / 2 + ny * h];
	const a0 = Math.atan2(start[1] - center[1], start[0] - center[0]);
	const steps = Math.max(6, Math.ceil(Math.abs(angleDeg) / 5));
	const points = [];
	for (let step = 1; step < steps; step += 1) {
		const angle = a0 + theta * (step / steps);
		points.push([center[0] + radius * Math.cos(angle), center[1] + radius * Math.sin(angle)]);
	}
	points.push(end);
	return points;
}

function sourceToPoints(source) {
	if (!Array.isArray(source) || source.length < 2) return [];
	const points = [[Number(source[0]), Number(source[1])]];
	let index = 2;
	while (index < source.length) {
		const token = source[index];
		if (token === 'L') {
			points.push([Number(source[index + 1]), Number(source[index + 2])]);
			index += 3;
		} else if (token === 'ARC' || token === 'CARC') {
			const angle = Number(source[index + 1]);
			const end = [Number(source[index + 2]), Number(source[index + 3])];
			points.push(...arcPoints(points[points.length - 1], end, angle));
			index += 4;
		} else {
			break;
		}
	}
	return points;
}

function normalizeLoop(points) {
	const result = [];
	for (const point of points) {
		if (!Number.isFinite(point[0]) || !Number.isFinite(point[1])) continue;
		const last = result[result.length - 1];
		if (last && Math.abs(last[0] - point[0]) < 1e-9 && Math.abs(last[1] - point[1]) < 1e-9) continue;
		result.push(point);
	}
	if (result.length > 2) {
		const first = result[0];
		const last = result[result.length - 1];
		if (Math.abs(first[0] - last[0]) < 1e-9 && Math.abs(first[1] - last[1]) < 1e-9) result.pop();
	}
	return result;
}

function joinOpenEdges(edges) {
	const loops = [];
	const remaining = edges.slice();
	while (remaining.length > 0 && loops.length < 32) {
		const first = remaining.shift();
		const loop = [first[0], first[1]];
		let end = first[1];
		let guard = 0;
		while (guard < edges.length + 2) {
			guard += 1;
			const index = remaining.findIndex(
				(edge) =>
					(Math.abs(edge[0][0] - end[0]) < 1e-6 && Math.abs(edge[0][1] - end[1]) < 1e-6) ||
					(Math.abs(edge[1][0] - end[0]) < 1e-6 && Math.abs(edge[1][1] - end[1]) < 1e-6)
			);
			if (index < 0) break;
			const next = remaining.splice(index, 1)[0];
			if (Math.abs(next[0][0] - end[0]) < 1e-6 && Math.abs(next[0][1] - end[1]) < 1e-6) {
				loop.push(next[1]);
				end = next[1];
			} else {
				loop.push(next[0]);
				end = next[0];
			}
			const start = loop[0];
			if (Math.abs(start[0] - end[0]) < 1e-6 && Math.abs(start[1] - end[1]) < 1e-6) break;
		}
		const closed = normalizeLoop(loop);
		if (closed.length >= 3) loops.push(closed);
	}
	return loops;
}

async function readOutline() {
	const loops = [];
	const edges = [];
	const polylines = (await eda.pcb_PrimitivePolyline.getAll()).filter(
		(primitive) => Number(primitive.getState_Layer()) === OUTLINE_LAYER
	);
	for (const primitive of polylines) {
		const polygon = primitive.getState_Polygon();
		if (!polygon) continue;
		let points = [];
		try {
			const source = polygon.getSource();
			points = sourceToPoints(source);
		} catch {
			points = [];
		}
		if (points.length < 2) {
			points = await polygon.discretize({});
		}
		if (!points || points.length < 2) continue;
		const loop = normalizeLoop(points.map((point) => [toMm(point.x ?? point[0]), toMm(point.y ?? point[1])]));
		if (loop.length >= 3) loops.push(loop);
		else if (loop.length === 2) edges.push([loop[0], loop[1]]);
	}
	try {
		const lines = (await eda.pcb_PrimitiveLine.getAll()).filter(
			(line) => Number(line.getState_Layer()) === OUTLINE_LAYER
		);
		for (const line of lines) {
			const a = [toMm(line.getState_StartX()), toMm(line.getState_StartY())];
			const b = [toMm(line.getState_EndX()), toMm(line.getState_EndY())];
			if (Math.abs(a[0] - b[0]) > 1e-9 || Math.abs(a[1] - b[1]) > 1e-9) edges.push([a, b]);
		}
	} catch (error) {
		if (!polylines.length) throw error;
		warnings.push(`PCB_PrimitiveLine 读取不可用，已只用折线：${String(error.message || error)}`);
	}
	loops.push(...joinOpenEdges(edges));
	loops.sort((a, b) => polygonArea(b) - polygonArea(a));
	if (!loops.length) throw new Error('未找到闭合板框（BOARD_OUTLINE layer 11）');
	if (loops.length > 1) warnings.push(`板框层有 ${loops.length} 个闭合环；最大环作外轮廓，其余按挖槽记录`);
	return loops;
}

function parseNumber(value) {
	if (typeof value === 'number' && Number.isFinite(value)) return value;
	if (value === null || value === undefined) return undefined;
	const text = String(value).trim().replace(',', '.');
	const match = text.match(/(-?\d+(?:\.\d+)?)\s*(mW|mw|W|w)?/);
	if (!match) return undefined;
	const number = Number(match[1]);
	if (!Number.isFinite(number)) return undefined;
	const unit = (match[2] || '').toLowerCase();
	if (unit === 'mw') return number / 1000;
	return number;
}

function firstProperty(properties, keys) {
	for (const key of keys) {
		if (properties && properties[key] !== undefined) return properties[key];
	}
	return undefined;
}

function parsePower(properties) {
	const raw = firstProperty(properties, ['Power', 'Power Dissipation', 'Power(W)', 'Dissipation', '功耗']);
	return parseNumber(raw);
}

function parseLimit(properties) {
	const raw = firstProperty(properties, [
		'Tj Max',
		'Tj(max)',
		'Max Junction Temperature',
		'Junction Temperature Max',
		'结温上限',
	]);
	return parseNumber(raw);
}

function stackupUnitToMm(unit) {
	const normalized = String(unit || 'mm').trim().toLowerCase();
	if (normalized.includes('mil')) return MIL_TO_MM;
	if (normalized.includes('inch')) return 25.4;
	return 1;
}

function readCopperCoverage(pcbInfo) {
	const lines = String(pcbInfo || '').split(/\r?\n/);
	const ratios = [];
	for (const line of lines) {
		if (!line.includes('%')) continue;
		if (line.includes('露铜')) continue;
		if (!/(铜|copper|top|bottom|inner|L\d)/i.test(line)) continue;
		const matches = line.match(/(\d+(?:\.\d+)?)\s*%/g) || [];
		for (const match of matches) {
			const ratio = Number(match.replace('%', '').trim()) / 100;
			if (Number.isFinite(ratio) && ratio >= 0 && ratio <= 1) ratios.push(ratio);
		}
	}
	return ratios;
}

function polygonSourceLoops(path) {
	if (!path) return [];
	try {
		if (typeof path.toPolygon === 'function') {
			const polygons = path.toPolygon();
			if (Array.isArray(polygons) && polygons.length) return polygons.map((poly) => poly.getSource ? poly.getSource() : poly);
		}
	} catch {}
	try {
		if (typeof path.getSource === 'function') return [path.getSource()];
	} catch {}
	return [];
}

async function readVias() {
	if (!eda.pcb_PrimitiveVia || typeof eda.pcb_PrimitiveVia.getAll !== 'function') {
		warnings.push('PCB_PrimitiveVia.getAll 不可用，过孔清单未导出');
		return [];
	}
	const primitives = await eda.pcb_PrimitiveVia.getAll();
	const vias = [];
	for (const primitive of primitives || []) {
		const diameter = Number(primitive.getState_Diameter());
		const holeDiameter = Number(primitive.getState_HoleDiameter());
		const x = Number(primitive.getState_X());
		const z = Number(primitive.getState_Y());
		if (!Number.isFinite(x) || !Number.isFinite(z) || !Number.isFinite(diameter) || diameter <= 0 || diameter > 50) continue;
		vias.push({
			x_mm: toMm(x),
			z_mm: toMm(z),
			diameter_mm: toMm(diameter),
			hole_diameter_mm: Number.isFinite(holeDiameter) && holeDiameter > 0 ? toMm(holeDiameter) : undefined,
			net: String(primitive.getState_Net() || ''),
			via_type: String(primitive.getState_ViaType() || ''),
		});
	}
	if (!vias.length) warnings.push('未读取到有效过孔；热过孔等效占比按 0 处理');
	return vias;
}

async function readCopperPolygons() {
	if (!eda.pcb_PrimitivePoured || typeof eda.pcb_PrimitivePoured.getAll !== 'function') {
		warnings.push('PCB_PrimitivePoured.getAll 不可用，覆铜多边形清单未导出');
		return [];
	}
	const pours = await eda.pcb_PrimitivePoured.getAll();
	const polygons = [];
	for (const pour of pours || []) {
		let layerId;
		try { layerId = Number(pour.getState_Layer()); } catch { layerId = undefined; }
		const fills = pour.getState_PourFills() || [];
		for (const fill of fills) {
			for (const source of polygonSourceLoops(fill.path)) {
				const points = sourceToPoints(source).map((point) => [toMm(point[0]), toMm(point[1])]);
				if (points.length < 3) continue;
				polygons.push({
					layer_id: Number.isFinite(layerId) && layerId > 0 ? layerId : undefined,
					net: String(fill.net || ''),
					kind: 'pour',
					points_mm: points,
					area_mm2: polygonArea(points),
				});
			}
		}
	}
	if (!polygons.length) warnings.push('未读取到有效覆铜多边形；铜层覆盖率仍按 PCB 信息百分比估算');
	return polygons;
}

function parseProtelComponents(text) {
	const components = new Map();
	const blocks = String(text || '').match(/\[[\s\S]*?\]/g) || [];
	for (const block of blocks) {
		const lines = block.split(/\r?\n/).map((line) => line.trim());
		const fields = {};
		for (let i = 1; i < lines.length - 1; i += 1) {
			const key = lines[i];
			if (['DESIGNATOR', 'FOOTPRINT', 'PARTTYPE', 'DESCRIPTION', 'DEVICE', 'VALUE'].includes(key)) {
				fields[key] = lines[i + 1] || '';
			}
		}
		if (fields.DESIGNATOR) components.set(fields.DESIGNATOR, fields);
	}
	return components;
}

function parseProtelNets(text) {
	const nets = [];
	const blocks = String(text || '').match(/\r?\n\(\r?\n[\s\S]*?\r?\n\)/g) || [];
	for (const block of blocks) {
		const body = block.replace(/^\s*\(\s*/, '').replace(/\s*\)\s*$/, '');
		const lines = body.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
		if (!lines.length) continue;
		const name = lines[0].trim();
		const pins = [];
		for (const line of lines.slice(1)) {
			if (line === ')') continue;
			const parts = line.split(/\s+/);
			const token = parts[0] || '';
			const split = token.lastIndexOf('-');
			if (split <= 0) continue;
			pins.push({
				ref: token.slice(0, split),
				pin: token.slice(split + 1),
				footprint: parts[1] || '',
				pin_type: parts[2] || '',
			});
		}
		if (name && pins.length) nets.push({ name, pins });
	}
	return nets;
}

function parseBomCsv(text) {
	const rows = [];
	const lines = String(text || '').split(/\r?\n/).filter((line) => line.trim());
	if (!lines.length) return rows;
	const header = lines[0].split('\t');
	const index = (name) => header.findIndex((item) => item.trim() === name);
	const refIndex = index('Designator');
	const valueIndex = index('Comment');
	const footprintIndex = index('Footprint');
	const supplierIndex = index('Supplier Part');
	const manufacturerIndex = index('Manufacturer Part');
	const deviceIndex = index('Device');
	for (const line of lines.slice(1)) {
		const cells = line.split('\t');
		const refs = (cells[refIndex] || '').split(/[,\s]+/).filter(Boolean);
		for (const ref of refs) {
			rows.push({
				ref,
				value: cells[valueIndex] || '',
				footprint: cells[footprintIndex] || '',
				supplier_part: cells[supplierIndex] || '',
				manufacturer_part: cells[manufacturerIndex] || '',
				device: cells[deviceIndex] || '',
			});
		}
	}
	return rows;
}

function modelHeightMm(model) {
	if (!model || !model.name) return 0;
	const match = String(model.name).match(/L([0-9.]+)-W([0-9.]+)-H([0-9.]+)/i);
	if (!match) return 0;
	const value = Number(match[3]);
	return Number.isFinite(value) && value > 0 ? value : 0;
}

async function sha256Hex(blob) {
	try {
		const buffer = await blob.arrayBuffer();
		const digest = await crypto.subtle.digest('SHA-256', buffer);
		return Array.from(new Uint8Array(digest)).map((byte) => byte.toString(16).padStart(2, '0')).join('');
	} catch {
		return '';
	}
}

const projectInfo = await eda.dmt_Project.getCurrentProjectInfo();
let boardInfo = await eda.dmt_Board.getCurrentBoardInfo();
if (!boardInfo) {
	const boards = await eda.dmt_Board.getAllBoardsInfo();
	boardInfo = boards && boards.length ? boards[0] : undefined;
}
if (!boardInfo || !boardInfo.pcb || !boardInfo.pcb.uuid) throw new Error('当前工程没有可导出的 PCB');

const tabId = await eda.dmt_EditorControl.openDocument(boardInfo.pcb.uuid);
if (!tabId || !(await eda.dmt_EditorControl.waitForDocumentReady(tabId))) throw new Error('PCB 文档未就绪');

const loops = await readOutline();
const outline_mm = loops[0];
const cutouts_mm = loops.slice(1);

const stack = await eda.pcb_Layer.getStackup();
if (!stack || !Array.isArray(stack.layers) || stack.layers.length === 0) throw new Error('读取物理叠层失败');
const unitFactor = stackupUnitToMm(stack.unit);
const stackup = stack.layers
	.slice()
	.sort((a, b) => Number(a.zIndex) - Number(b.zIndex))
	.map((layer) => ({
		name: String(layer.layerName || layer.layerType || ''),
		kind: String(layer.kind || '').toLowerCase(),
		t_mm: Number(layer.thickness) * unitFactor,
		coverage: undefined,
		k_w_mk: layer.kind === 'dielectric' ? 0.3 : undefined,
		material: String(layer.material || ''),
	}));
const thickness_mm = Number(stack.totalThickness) * unitFactor;

let pcbInfo = '';
try {
	const infoFile = await eda.pcb_ManufactureData.getPcbInfoFile('thermal-studio-pcb-info');
	if (infoFile) pcbInfo = await infoFile.text();
} catch (error) {
	warnings.push(`读取 PCB 信息失败：${error && error.message ? error.message : error}`);
}
const copper_coverage = readCopperCoverage(pcbInfo);
if (!copper_coverage.length) warnings.push('未从 PCB 信息解析到铜覆盖率；导入时按 0.5 估算');

const vias = await readVias();
const copper_polygons = await readCopperPolygons();

let step = { path: '', size: 0, sha256: '' };
try {
	const file = await eda.pcb_ManufactureData.get3DFile(
		'thermal-studio-board',
		'step',
		['Component Model'],
		'Outfit',
		true
	);
	if (file) {
		const edaPath = String(await eda.sys_FileSystem.getEdaPath()).replace(/\\/g, '/').replace(/\/$/, '');
		const stepPath = `${edaPath}/thermal-studio-board.step`;
		try {
			await eda.sys_FileSystem.deleteFileInFileSystem(stepPath, true);
		} catch {}
		const saved = await eda.sys_FileSystem.saveFileToFileSystem(stepPath, file);
		if (saved) {
			step = { path: stepPath, size: Number(file.size) || 0, sha256: await sha256Hex(file) };
		} else {
			warnings.push('STEP 3D 模型写入被拒绝');
		}
	} else {
		warnings.push('嘉立创 EDA 没有返回 STEP 3D 模型');
	}
} catch (error) {
	warnings.push(`STEP 3D 模型导出失败：${error && error.message ? error.message : error}`);
}

const components = [];
const geometryCache = new Map();
const componentPrimitives = await eda.pcb_PrimitiveComponent.getAll();
for (const component of componentPrimitives) {
	const reference = String(component.getState_Designator() || '').trim();
	if (!reference) continue;
	const footprint = component.getState_Footprint();
	const model3d = component.getState_Model3D();
	const modelHeight = modelHeightMm(model3d);
	const properties = component.getState_OtherProperty() || {};
	let body = { minX: 0, minY: 0, maxX: 0, maxY: 0 };
	let footprintName = footprint && footprint.name ? footprint.name : '';
	if (footprint && footprint.uuid) {
		const key = `${footprint.libraryUuid || ''}/${footprint.uuid}`;
		let geometry = geometryCache.get(key);
		if (!geometry) {
			try {
				geometry = await eda.lib_Footprint.getGeometry(footprint.uuid, footprint.libraryUuid);
				geometryCache.set(key, geometry);
			} catch (error) {
				warnings.push(`${reference} 封装几何读取失败：${error && error.message ? error.message : error}`);
			}
		}

		if (geometry && (geometry.bodyBBox || geometry.fullBBox)) body = geometry.bodyBBox || geometry.fullBBox;
	}
	let placementX = toMm(component.getState_X());
	let placementY = toMm(component.getState_Y());
	const rotation = Number(component.getState_Rotation()) || 0;
	let w_mm = Math.max(0, (Number(body.maxX) - Number(body.minX)) * MIL_TO_MM);
	let d_mm = Math.max(0, (Number(body.maxY) - Number(body.minY)) * MIL_TO_MM);
	if (w_mm <= 0 || d_mm <= 0) {
		try {
			const pins = await eda.pcb_PrimitiveComponent.getAllPinsByPrimitiveId(component.getState_PrimitiveId());
			const angle = -rotation * Math.PI / 180;
			const cos = Math.cos(angle);
			const sin = Math.sin(angle);
			let minX = Infinity;
			let minY = Infinity;
			let maxX = -Infinity;
			let maxY = -Infinity;
			for (const pin of pins || []) {
				const pad = Array.isArray(pin.pad) ? pin.pad : [];
				const padW = Number(pad[1]) || 0;
				const padH = Number(pad[2]) || padW;
				const dx = Number(pin.x) - Number(component.getState_X());
				const dy = Number(pin.y) - Number(component.getState_Y());
				const localX = dx * cos - dy * sin;
				const localY = dx * sin + dy * cos;
				minX = Math.min(minX, localX - padW / 2);
				maxX = Math.max(maxX, localX + padW / 2);
				minY = Math.min(minY, localY - padH / 2);
				maxY = Math.max(maxY, localY + padH / 2);
			}
			if (Number.isFinite(minX)) {
				const localCx = (minX + maxX) / 2;
				const localCy = (minY + maxY) / 2;
				const radians = rotation * Math.PI / 180;
				placementX = toMm(Number(component.getState_X()) + localCx * Math.cos(radians) - localCy * Math.sin(radians));
				placementY = toMm(Number(component.getState_Y()) + localCx * Math.sin(radians) + localCy * Math.cos(radians));
				w_mm = (maxX - minX) * MIL_TO_MM;
				d_mm = (maxY - minY) * MIL_TO_MM;
			}
		} catch (error) {
			warnings.push(`${reference} 焊盘包围盒读取失败：${error && error.message ? error.message : error}`);
		}
	}
	if (w_mm <= 0 || d_mm <= 0) warnings.push(`${reference} 封装 ${footprintName || '未知'} 缺少本体包围盒`);

	components.push({
		ref: reference,
		footprint: footprintName,
		x_mm: placementX,
		z_mm: placementY,
		w_mm,
		d_mm,
		h_mm: modelHeight > 0 ? modelHeight : 1.0,
		rotation_deg: Number(component.getState_Rotation()) || 0,
		layer_id: Number(component.getState_Layer()) || 1,
		power_w: parsePower(properties),
		t_limit_c: parseLimit(properties),
		theta_jb: parseNumber(firstProperty(properties, ['ThetaJB', 'Theta JB', 'Rth(j-b)'])),
		theta_jc: parseNumber(firstProperty(properties, ['ThetaJC', 'Theta JC', 'Rth(j-c)'])),
		model_3d: model3d
			? {
					uuid: String(model3d.uuid || ''),
					library_uuid: String(model3d.libraryUuid || ''),
					name: String(model3d.name || ''),
				}
			: undefined,
		attrs: {
			Value: properties.Value === undefined ? '' : String(properties.Value),
			Description: properties.Description === undefined ? '' : String(properties.Description),
			SupplierPart: properties['Supplier Part'] === undefined ? '' : String(properties['Supplier Part']),
			Model3D: model3d && model3d.name ? String(model3d.name) : '',
		},
	});
}
if (!components.length) throw new Error('PCB 上没有可导出的器件');

for (const layer of stackup) {
	if (layer.kind !== 'copper') continue;
	const index = stackup.filter((item, i) => item.kind === 'copper' && i < stackup.indexOf(layer)).length;
	if (index < copper_coverage.length) layer.coverage = copper_coverage[index];
}

let schematic = { page: '', netlist_format: 'Protel2', nets: [], bom: [] };
try {
	const boards = await eda.dmt_Board.getAllBoardsInfo();
	const board = (boards || []).find((item) => item.pcb && item.pcb.uuid === boardInfo.pcb.uuid);
	const page = board && board.schematic && board.schematic.page && board.schematic.page.length
		? board.schematic.page[0].uuid
		: '';
	if (page) {
		const tab = await eda.dmt_EditorControl.openDocument(page);
		if (tab && (await eda.dmt_EditorControl.waitForDocumentReady(tab))) {
			const netFile = await eda.sch_ManufactureData.getNetlistFile('thermal-studio-net', 'Protel2');
			const netText = netFile ? await netFile.text() : '';
			const bomFile = await eda.sch_ManufactureData.getBomFile('thermal-studio-bom', 'csv');
			const bomText = bomFile ? await bomFile.text() : '';
			const nets = parseProtelNets(netText);
			const bom = parseBomCsv(bomText);
			const bomByRef = new Map(bom.map((item) => [item.ref, item]));
			for (const component of components) {
				const item = bomByRef.get(component.ref);
				if (!item) continue;
				if (!component.attrs.Value) component.attrs.Value = item.value;
				component.attrs.Device = item.device;
				component.attrs.ManufacturerPart = item.manufacturer_part;
				component.attrs.BomFootprint = item.footprint;
			}
			schematic = { page, netlist_format: 'Protel2', nets, bom };
			if (!nets.length) warnings.push('原理图网表解析为空');
			if (!bom.length) warnings.push('原理图 BOM 解析为空');
		} else {
			warnings.push('原理图页面未就绪，跳过网表/BOM');
		}
	} else {
		warnings.push('当前板没有原理图页，跳过网表/BOM');
	}
} catch (error) {
	warnings.push(`原理图网表/BOM 导出失败：${error && error.message ? error.message : error}`);
}

const projectName = String(projectInfo && (projectInfo.friendlyName || projectInfo.name || projectInfo.projectName) || '').trim();
return {
	schema: 'thermal-eda/export/v1',
	source: {
		tool: 'lceda-pro',
		version: eda.sys_Environment.getEditorCurrentVersion(),
		project: projectName,
		board: String(boardInfo.name || ''),
		pcb: String(boardInfo.pcb.uuid),
		exported_at: new Date().toISOString(),
		step_path: step.path,
		step_sha256: step.sha256,
		step_size: step.size,
	},
	board: {
		outline_mm,
		cutouts_mm,
		thickness_mm,
		stackup,
		copper_coverage,
		copper_layers: stackup.filter((layer) => layer.kind === 'copper').length,
		pcb_info: pcbInfo.slice(0, 4000),
		vias,
		copper_polygons,
	},
	components,
	schematic,
	warnings,
};
