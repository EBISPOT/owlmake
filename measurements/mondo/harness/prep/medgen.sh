# small files in place of the folder that `wget -r ftp://ftp.ncbi.nlm.nih.gov/pub/medgen/` fetches, as bin/medgen2obo.pl reads them
P=sources/medgen/ftp.ncbi.nlm.nih.gov/pub/medgen; mkdir -p $P
gzip -n > $P/medgen_pubmed_lnk.txt.gz <<'X'
100|C0000001|disease one|11111
200|C0000002|disease two|22222
300|C0000003|tumour|33333
X
gzip -n > $P/MGCONSO.RRF.gz <<'X'
#CUI|TS|STT|ISPREF|AUI|SAUI|SCUI|SDUI|SAB|TTY|CODE|STR|SUPPRESS|
C0000001|P|PF|Y|A1||||MSH|MH|D000001|Alexander disease|N|
C0000001|S|PF|Y|A2||||SNOMEDCT_US|SY|81854007|Fibrinoid {type} "leukodystrophy"|N|
C0000002|P|PF|Y|A3||||NCI|PT|C0002|Leukodystrophy|N|
C0000002|S|PF|Y|A4|||Orphanet_68356|ORDO|PT|68356|Leukodystrophies|N|
C0000003|P|PF|Y|A5||||NCI|PT|C0003|Glioma|N|
C0000004|P|PF|Y|A6||||MSH|MH|D000004|GFAP gene|N|
X
gzip -n > $P/MGREL.RRF.gz <<'X'
#CUI1|AUI1|STYPE1|REL|CUI2|AUI2|RELA|RUI|SAB|SL|SUPPRESS|
C0000002|A3|AUI|PAR|C0000001|A1|isa|R1|SNOMEDCT_US|SNOMEDCT_US|N|
C0000004|A6|AUI|RO|C0000001|A1|has_causative_gene|R2|MSH|MSH|N|
C0000001|A1|AUI|SIB|C0000003|A5||R3|MSH|MSH|N|
X
gzip -n > $P/MGSTY.RRF.gz <<'X'
#CUI|TUI|STN|STY|ATUI|
C0000001|T047|B2.2.1.2.1|Disease or Syndrome|AT1|
C0000002|T047|B2.2.1.2.1|Disease or Syndrome|AT2|
C0000003|T191|B2.2.1.2.1.2|Neoplastic Process|AT3|
C0000004|T028|A1.2.3.5|Gene or Genome|AT4|
X
touch sources/medgen/fetch
