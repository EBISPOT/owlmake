# lines.tsv: REPO CASE LINE, the line after `make`; every repository has qc and release but where its own workflows run others
R6="ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' "; R10="ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' "; F="IMP=false PAT=false MIR=false"
own={
"pbpko":[("qc",R6+"IMP=false PAT=false MIR=false test"),("release",R6+"prepare_release_fast"),("metadata",R6+"metadata_release_test")],
"drosophila-anatomy-developmental-ontology":[("qc",R6+"travis_checks "+F),("release",R6+"prepare_release "+F),("integration","fbbt.owl ../mappings/fbbt.sssom.tsv MIR=false IMP=false PAT=false")],
}
more={
"adult-mouse-anatomy-ontology":[("fast",R6+"GITHUB_ACTION=true prepare_release_fast"),("imports",R10+"GITHUB_ACTION=true refresh-imports"),("components",R10+"GITHUB_ACTION=true recreate-components")],
"c-elegans-gross-anatomy-ontology":[("diff","IMP=FALSE PAT=FALSE MIR=FALSE wbbt.owl")],
"GENO-ontology":[("fast",R6+"prepare_release_fast")],
"prefer_ontology":[("diff","IMP=FALSE PAT=FALSE MIR=FALSE prefer-base.owl")],
"mammalian-phenotype-ontology":[("fast",R10+"GITHUB_ACTION=true prepare_release_fast"),("diff","IMP=FALSE PAT=FALSE MIR=FALSE mp.owl"),("definitions",R10+"GITHUB_ACTION=true ../patterns/definitions.owl"),("patternised",R10+"GITHUB_ACTION=true remove_patternised_classes"),("imports",R10+"GITHUB_ACTION=true refresh-imports")],
"fypo":[("own_release",R6+"GITHUB_ACTION=true synonyms fix_quality_issue clear_obsoletes prepare_release_fast normalise_xsd_string"),("definitions",R10+"GITHUB_ACTION=true ../patterns/definitions.owl"),("imports",R10+"GITHUB_ACTION=true refresh-imports")],
"pato":[("fast",R6+"GITHUB_ACTION=true prepare_release_fast"),("diff","IMP=FALSE PAT=FALSE MIR=FALSE pato.owl"),("components",R10+"GITHUB_ACTION=true recreate-components"),("imports",R10+"GITHUB_ACTION=true refresh-imports")],
"vertebrate-breed-ontology":[("dadis_local",R6+"GITHUB_ACTION=true IMP=false MIR=false dadis-local-sync"),("dadis_trans",R6+"GITHUB_ACTION=true IMP=false MIR=false dadis-transboundary-sync")],
}
for r in "biological-spatial-ontology unit-ontology fbbi drosophila-developmental-ontology ogms zebrafish-anatomical-ontology c-elegans-development-ontology c-elegans-gross-anatomy-ontology hao GENO-ontology pbpko idpo".split(): more.setdefault(r,[]).append(("imports",R6+"refresh-imports"))
more["semanticchemistry"]=[("full",R6+"prepare_release")]
o=open("/home/user/small-odk/lines.tsv","w")
for l in open("/home/user/small-odk/survey.tsv"):
    r=l.split("\t")[0].split("/")[1]
    for c,a in own.get(r,[("qc",R6+"test "+F),("release",R6+"prepare_release "+F)])+more.get(r,[]): o.write(f"{r}\t{c}\t{a}\n")
