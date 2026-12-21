export const stages = [
    ['active','success','','Active','Aktif'],
    ['planned','planned','pencil','Draft','Draf'],
    ['archived','neutral','archive','Archived','Diarsipkan'],
    ['provisioning','info','loader-circle','Provisioning','Menyiapkan']
  ] as const;

export function newDraft(output: 'en' | 'id') {
  return { name: '', description: '', goal: '', constraints: '', output, slug: '', step: 0 };
}
export type Draft = ReturnType<typeof newDraft>;
