import { describe, expect, it } from 'vitest';
import { deliveryError, reportNotice, reportTitle } from './reports';

describe('report presentation', () => {
  it('translates only titles Crewbit generates', () => {
    expect(reportTitle('Execution failed', false, 'execution')).toBe('Eksekusi gagal');
    expect(reportTitle('End of working period', false, 'period')).toBe('Akhir periode kerja');
    expect(reportTitle('Recruitment approval: Vera', false, 'recruitment')).toBe('Persetujuan rekrutmen: Vera');
    expect(reportTitle('Task completed', false, 'submitted')).toBe('Task completed');
    expect(reportTitle('Recruitment approval: Vera', false, 'task')).toBe('Recruitment approval: Vera');
    expect(reportTitle('Migrate the exports', false, 'execution')).toBe('Migrate the exports');
    expect(reportTitle('Execution failed', true, 'execution')).toBe('Execution failed');
  });
  it('translates the manager notices and keeps everything else as written', () => {
    expect(reportNotice("Ana's manager is unavailable, so its reports come to you as configured.", false)).toContain('Manajer Ana tidak tersedia');
    expect(reportNotice('A manager is unavailable. Reports sent to them are kept; nothing was rerouted.', false)).toMatch(/^Seorang manajer tidak tersedia/);
    expect(reportNotice('Ana: the build is blocked', false)).toBe('Ana: the build is blocked');
  });
  it('describes delivery errors without showing a code', () => {
    expect(deliveryError('AUTH_FAILED', false)).toBe('Saluran menolak kredensial');
    expect(deliveryError('SOMETHING_NEW', true)).toBe('The channel reported an error');
  });
});
