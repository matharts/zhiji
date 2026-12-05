import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { names, output, prepare, root } from './references.ts';
import type { DayRow } from './references.ts';
import { runCli } from '../cli.ts';

const resultDir = join(output, 'results');
const manifest = join(root, 'tools/calendar-validation/Cargo.toml');
const target = 'zhiji-calendar-validation';

interface CalendarOutput {
  date: number[];
  lunar: number[];
  back: number[];
}

interface TermOutput {
  year: number;
  index: number;
  actual: number[];
  calendar_day: number[];
}

interface BoundaryReport {
  solar_month_boundary_checks: number;
  lunar_month_boundary_checks: number;
  solar_daily_checks: number;
  lunar_daily_checks: number;
  boundary_panics: unknown[];
  issues: unknown[];
  endpoints: unknown;
}

interface CalendarComparison {
  differences: { date: number[]; reference: number[]; actual: number[] }[];
  roundtripIssues: { date: number[]; back: number[] }[];
}

interface TermDifference {
  year: number;
  name: string;
  reference: number[];
  actual: number[];
}

interface MinuteComparison extends TermDifference {
  difference_seconds: number;
}

interface DifferenceGroup {
  start: number[];
  end: number[];
  count: number;
}

// 对验证报告中的有限 JSON 结构做严格字段顺序一致比较。
const equal = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);
// 参考表均使用同一 UTC 表示法，统一换算后再计算时间差。
const milliseconds = (a: number[]): number => Date.UTC(a[0], a[1] - 1, ...a.slice(2));
// 返回实际时刻减参考时刻的秒数，保留差异方向。
export const termDifference = (actual: number[], reference: number[]): number => (milliseconds(actual) - milliseconds(reference)) / 1000;

/** 逐行核对输入身份、农历差异和往返异常，未知农历月不强行比较。 */
export function compareCalendar(rows: DayRow[], actual: CalendarOutput[]): CalendarComparison {
  assert.equal(actual.length, rows.length, 'missing engine outputs');
  const differences: CalendarComparison['differences'] = [], roundtripIssues: CalendarComparison['roundtripIssues'] = [];
  rows.forEach((row, i) => {
    const item = actual[i], date = row.slice(0, 3), reference = row.slice(3);
    assert(equal(item.date, date), 'engine output order or input lost');
    assert(item.lunar.length === 3 && item.lunar.every(Number.isInteger));
    if (!equal(item.back, date)) roundtripIssues.push({ date, back: item.back });
    if (item.lunar[0] !== reference[0] || (reference[1] !== 0 && item.lunar[1] !== reference[1]) || item.lunar[2] !== reference[2]) differences.push({ date, reference, actual: item.lunar });
  });
  return { differences, roundtripIssues };
}

/** 读取本次构建报告的可执行文件，遵循 Cargo 的实际目标目录与平台。 */
export function buildValidationExecutable(manifestPath: string, cwd: string, env: NodeJS.ProcessEnv = process.env): string {
  const messages = execFileSync('cargo', [
    'build', '--locked', '--offline', '--release', '--manifest-path', manifestPath,
    '--bin', target, '--message-format=json-render-diagnostics',
  ], { cwd, env, encoding: 'utf8', stdio: ['inherit', 'pipe', 'inherit'] });

  const executables = messages.split(/\r?\n/u).flatMap(line => {
    if (!line.startsWith('{')) return [];
    const artifact = JSON.parse(line) as {
      reason: string;
      target?: { name: string };
      executable?: string | null;
    };
    return artifact.reason === 'compiler-artifact' && artifact.target?.name === target && artifact.executable
      ? [artifact.executable] : [];
  });
  if (executables.length !== 1) {
    throw Error(`Expected one executable for ${target} from ${manifestPath}. Cargo reported ${executables.join(', ') || 'none'}.`);
  }
  return executables[0];
}

/** 用独立输入输出文件调用验证二进制，设置超时并读取结构化结果。 */
function invoke<T>(binary: string, mode: string, input?: unknown): T {
  const inPath = join(resultDir, `${mode}-input.json`), outPath = join(resultDir, `${mode}-actual.json`);
  if (input) writeFileSync(inPath, JSON.stringify(input) ?? '');
  execFileSync(binary, [mode, input ? inPath : '-', outPath], { cwd: root, stdio: 'inherit', timeout: 600000 });
  return JSON.parse(readFileSync(outPath, 'utf8')) as T;
}

/** 构建固定后端工具，执行独立参考、负向对照和全范围边界扫描并输出报告。 */
export function evaluate() {
  mkdirSync(resultDir, { recursive: true });
  const { data, summary: reference } = prepare();
  const binary = buildValidationExecutable(manifest, root);
  const actual = invoke<CalendarOutput[]>(binary, 'calendar', data.days);
  const calendar = compareCalendar(data.days, actual);
  const altered = structuredClone(actual);
  altered[0].lunar[2] += 1;
  assert.equal(compareCalendar(data.days, altered).differences.length, calendar.differences.length + 1, 'negative comparison control failed');
  writeFileSync(join(resultDir, 'calendar-differences.json'), JSON.stringify(calendar, null, 2) + '\n');
  console.log(`Calendar comparison: ${data.days.length} dates, ${calendar.differences.length} disagreements, ${calendar.roundtripIssues.length} round-trip issues`);

  const termKeys: [number, number][] = data.terms.map(([y, i]) => [y, i]);
  const termActual = invoke<TermOutput[]>(binary, 'terms', termKeys);
  assert.equal(termActual.length, termKeys.length);
  const termsByKey = new Map<string, TermOutput>(termActual.map(x => [`${x.year}/${x.index}`, x]));
  assert.equal(termsByKey.size, termKeys.length, 'duplicate term output');
  const termDates: TermDifference[] = data.terms.flatMap(([y, i, m, d]) => {
    const item = termsByKey.get(`${y}/${i}`);
    assert(item && item.actual.length === 6 && item.actual[0] === y, 'wrong term identity');
    return equal(item.actual.slice(0, 3), [y, m, d]) ? [] : [{ year: y, name: names[i], reference: [y, m, d], actual: item.actual }];
  });
  const calendarTermDates: TermDifference[] = data.terms.flatMap(([y, i, m, d]) => {
    const item = termsByKey.get(`${y}/${i}`);
    assert(item);
    return equal(item.calendar_day, [y, m, d]) ? [] : [{ year: y, name: names[i], reference: [y, m, d], actual: item.calendar_day }];
  });
  const minutes: MinuteComparison[] = data.cwa.map(([y, i, m, d, h, min]) => {
    const item = termsByKey.get(`${y}/${i}`);
    assert(item);
    const reference = [y, m, d, h, min, 0];
    return { year: y, name: names[i], reference, actual: item.actual, difference_seconds: termDifference(item.actual, reference) };
  });
  assert(minutes.every(x => Number.isFinite(x.difference_seconds)));
  const minuteMax = minutes.reduce((a, b) => Math.abs(a.difference_seconds) >= Math.abs(b.difference_seconds) ? a : b);
  writeFileSync(join(resultDir, 'term-instant-date-differences.json'), JSON.stringify(termDates, null, 2) + '\n');
  writeFileSync(join(resultDir, 'term-calendar-date-differences.json'), JSON.stringify(calendarTermDates, null, 2) + '\n');
  writeFileSync(join(resultDir, 'term-minute-comparison.json'), JSON.stringify(minutes, null, 2) + '\n');
  console.log(`Solar terms: ${termKeys.length} date references, ${calendarTermDates.length} calendar-date and ${termDates.length} instant-projected-date disagreements; ${minutes.length} minute references, maximum ${Math.abs(minuteMax.difference_seconds)} seconds from printed minute`);

  console.log('Scanning every representable solar and lunar date in the numerical year range...');
  const bounds = invoke<BoundaryReport>(binary, 'boundaries');
  assert.equal(bounds.solar_month_boundary_checks, 9999 * 12 * 2, 'incomplete solar boundary scan');
  assert(bounds.lunar_month_boundary_checks > 9999 * 12 * 2, 'incomplete lunar boundary scan');
  const gregorianDays = 9999 * 365 + Math.floor(9999 / 4) - Math.floor(9999 / 100) + Math.floor(9999 / 400);
  const julianExtraBefore1582 = Math.floor(1581 / 100) - Math.floor(1581 / 400);
  assert.equal(bounds.solar_daily_checks, gregorianDays + julianExtraBefore1582 - 10, 'incomplete hybrid-calendar daily scan');
  assert(bounds.lunar_daily_checks > 354 * 9999, 'incomplete lunar daily scan');
  const groups: DifferenceGroup[] = [];
  for (const difference of calendar.differences) {
    const group = groups.at(-1);
    if (group && milliseconds(difference.date) - milliseconds(group.end) === 86400000) { group.end = difference.date; group.count++; }
    else groups.push({ start: difference.date, end: difference.date, count: 1 });
  }
  const summary = {
    library: 'tyme4rs 1.5.1', reference,
    calendar: { compared: actual.length, differences: calendar.differences.length, groups, roundtripIssues: calendar.roundtripIssues.length },
    terms: { dateReferences: termKeys.length, calendarDifferingDates: calendarTermDates.length, instantProjectionDifferingDates: termDates.length, minuteReferences: minutes.length, over30Seconds: minutes.filter(x => Math.abs(x.difference_seconds) > 30).length, over60Seconds: minutes.filter(x => Math.abs(x.difference_seconds) > 60).length, maximum: minuteMax },
    boundaries: bounds,
  };
  writeFileSync(join(resultDir, 'summary.json'), JSON.stringify(summary, null, 2) + '\n');
  console.log(JSON.stringify({ calendar: summary.calendar, terms: summary.terms, boundaries: { solar: bounds.solar_month_boundary_checks, lunar: bounds.lunar_month_boundary_checks, outsideDomainPanics: bounds.boundary_panics.length, issues: bounds.issues.length, endpoints: bounds.endpoints } }));
  console.log(`Artifacts: ${resultDir}`);
  console.log('CALENDAR_EVALUATION_COMPLETE');
  return summary;
}

runCli(() => { evaluate(); }, import.meta.main);
