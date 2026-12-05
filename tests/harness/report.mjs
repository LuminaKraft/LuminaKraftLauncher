import { stripVTControlCharacters } from 'node:util';

export function sanitize(value) {
    return stripVTControlCharacters(String(value))
        .replace(/\b(authorization|apikey|access[_-]?token|password)\s*[:=]\s*[^\r\n]+/gi, '$1=[redacted]')
        .replace(/\beyJ[\w-]+\.[\w-]+\.[\w-]+\b/g, '[redacted]')
        .replace(/(https?:\/\/[^\s?]+)\?[^\s"'<>]+/g, '$1?[redacted]')
        .replace(/(?:(?:\\\\\?\\)?[A-Za-z]:[\\/](?:Users|Documents and Settings)[\\/]|\/(?:home|Users)\/)[^\s"'|<>]+/gi, '[local path]');
}

export function rustReport(output) {
    const matches = [...output.matchAll(/^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; finished in ([\d.]+)s\s*$/gm)];
    if (!matches.length) throw new Error('incomplete libtest summary');
    // The launcher currently has one libtest target. Child output is captured by
    // libtest unless the case fails, so the final summary is the authoritative one.
    const [, state, passed, failed, ignored, , , seconds] = matches.at(-1);
    if (Number(passed) + Number(failed) === 0) throw new Error('libtest executed zero cases');
    return { counts: { passed: Number(passed), failed: Number(failed), skipped: Number(ignored) }, durationMs: Number(seconds) * 1000, result: state === 'ok' ? 'PASS' : 'FAIL' };
}

export function vitestReport(input) {
    const stats = JSON.parse(input);
    const fields = ['numPassedTests', 'numFailedTests', 'numPendingTests', 'numTodoTests'];
    if (fields.some(field => !Number.isInteger(stats[field]) || stats[field] < 0)) throw new Error('incomplete Vitest summary');
    const { numPassedTests: passed, numFailedTests: failed, numPendingTests, numTodoTests } = stats;
    if (passed + failed === 0) throw new Error('Vitest executed zero cases');
    const cases = (stats.testResults ?? []).flatMap(file => (file.assertionResults ?? []).map(test => ({
        name: sanitize(test.fullName),
        result: test.status === 'passed' ? 'PASS' : test.status === 'failed' ? 'FAIL' : 'SKIP',
        durationMs: typeof test.duration === 'number' ? test.duration : null,
        errors: (test.failureMessages ?? []).map(sanitize),
    })));
    return { counts: { passed, failed, skipped: numPendingTests + numTodoTests }, cases, result: stats.success && failed === 0 ? 'PASS' : 'FAIL' };
}

export function markdown(report) {
    const rows = report.suites.map(suite =>
        `| ${suite.name} | ${suite.kind} | ${suite.result} | ${suite.durationMs ?? '—'} | ${suite.evidence ?? '—'} |`);
    const errors = report.suites.flatMap(suite => (suite.errors ?? []).map(error => `- ${suite.name} — ${error.replace(/\s+/g, ' ')}`));
    return [
        '# Launcher test report', '', `Result **${report.result}**`,
        '', `Revision \`${report.revision}\` (${report.dirty ? 'dirty' : 'clean'})`,
        `Platform ${report.platform}, Node ${report.toolchain.node}, ${report.toolchain.cargo}`, '',
        '| Suite | Kind | Result | Duration (ms) | Evidence |',
        '| --- | --- | --- | ---: | --- |', ...rows, '',
        '## Counts', '',
        ...Object.entries(report.counts).map(([name, count]) => `- ${name} — ${count}`),
        '', '## Notes', '', ...errors, ...report.limitations.map(limit => `- ${limit}`), '',
    ].join('\n');
}
