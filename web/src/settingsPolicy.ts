type Field = readonly [key:string, label:string, local:string, control:'select'|'number'|'text', hint?:readonly [en:string, id:string]];

export const policyFields:Partial<Record<string,readonly Field[]>>={
  security:[
    ["toolPolicy","Crew tool policy","Kebijakan tool Crew","select"],
    ["sensitive","Sensitive actions","Tindakan sensitif","select"],
    ["sessionHours","Session lifetime (hours)","Durasi sesi (jam)","number"],
    ["masking","Secret masking","Penyamaran rahasia","select"],
  ],
  storage:[
    ["retention","Log retention (days)","Retensi log (hari)","number",["Retention cuts older log entries from the viewer. Applying a shorter period can remove log history.","Retensi menghapus entri lama dari penampil log. Periode lebih pendek dapat menghapus riwayat log."]],
    ["migration","Migration policy","Kebijakan migrasi","select"],
  ],
  execution:[
    ["runtime", "Default Engine", "Engine default", "select"],
    ["provider", "Default provider", "Provider default", "select"],
    ["model", "Default primary model", "Model utama default", "select"],
    ["fallback", "Fallback model", "Model cadangan", "select"],
    ["fallbackPolicy", "Fallback policy", "Kebijakan cadangan", "select", ["The fallback cannot retry a policy or permission denial.","Model cadangan tidak dapat mengulangi permintaan yang ditolak karena kebijakan atau izin."]],
    ["concurrency", "Maximum concurrent Crew Members", "Jumlah Crew Member bersamaan maksimum", "number"],
    ["timeout", "Execution timeout (seconds)", "Batas waktu eksekusi (detik)", "number"],
    ["retries", "Maximum recovery retries", "Percobaan pemulihan maksimum", "number"],
    ["cooldown", "Recovery cooldown (seconds)", "Jeda pemulihan (detik)", "number"],
    ["checkpoint", "Checkpoint interval (seconds)", "Interval checkpoint (detik)", "number"],
  ],
  development:[
    ["owner", "Default repository owner", "Pemilik repositori default", "select"],
    ["main", "Release branch policy", "Kebijakan branch rilis", "select"],
    ["develop", "Integration branch policy", "Kebijakan branch integrasi", "select"],
    ["issueName", "Issue naming format", "Format nama issue", "select"],
    ["branchName", "Issue branch format", "Format branch issue", "select"],
    ["approval", "Pull request approval", "Persetujuan pull request", "select"],
    ["ci", "CI/CD quality gates", "Quality gate CI/CD", "select"],
    ["testing", "Test suite", "Rangkaian pengujian", "select"],
    ["benchmark", "Benchmark", "Benchmark", "select"],
  ],
  knowledge:[
    ["vault", "Obsidian vault folder", "Folder vault Obsidian", "text", ["Use a relative folder such as workspace/vault.","Gunakan folder relatif seperti workspace/vault."]],
    ["retrieval", "Maximum retrieved notes", "Jumlah maksimum catatan yang diambil", "number"],
    ["context", "Context budget (tokens)", "Anggaran konteks (token)", "number"],
    ["sync", "Vault synchronization", "Sinkronisasi vault", "select"],
    ["validation", "Knowledge validation", "Validasi pengetahuan", "select"],
    ["scope", "Default knowledge scope", "Cakupan pengetahuan default", "select"],
    ["preference", "Global preference proposals", "Usulan preferensi global", "select"],
  ],
};
