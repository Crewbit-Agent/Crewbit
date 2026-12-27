import { describe, expect, it } from 'vitest';
import { crewInitials } from './crewAvatar';

describe('crewInitials', () => {
  it('uses the first two characters, upper-cased', () => {
    for (const [n, w] of [['Alexander', 'AL'], ['CEO', 'CE'], ['CTO', 'CT'], ['Backend Engineer', 'BA'], ['Software Engineer', 'SO'], ['QA Engineer', 'QA'], ['Hermes', 'HE']]) expect(crewInitials(n!)).toBe(w);
  });
  it('trims, handles one character, empty names and Unicode', () => {
    expect(crewInitials('  alex ')).toBe('AL');
    expect(crewInitials('x')).toBe('X');
    expect(crewInitials('   ')).toBe('');
    expect(crewInitials('élan')).toBe('ÉL');
    expect(crewInitials('日本語')).toBe('日本');
    expect(crewInitials('😀😀😀')).toBe('😀😀');
  });
});
