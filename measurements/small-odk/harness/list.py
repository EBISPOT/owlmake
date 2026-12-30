import re,yaml
rows=[l.split("|")[1:-1] for l in open("/home/user/owlmake/measurements/odk-repositories.md") if re.match(r"\| \S+/\S+ \| v1\.(6|6\.1|7) \|",l)]
done={"obophenotype/human-phenotype-ontology","obophenotype/uberon","ufbmi/dron","obophenotype/cell-ontology","obophenotype/bio-attribute-ontology","obophenotype/upheno","oborel/obo-relations"}
reg=yaml.safe_load(open("OBOFoundry.github.io/registry/ontologies.yml"))["ontologies"]
byrepo={}
for o in reg:
    r=(o.get("repository") or "").replace("https://github.com/","").strip("/").removesuffix(".git")
    byrepo.setdefault(r.lower(),[]).append(o["id"])
print(len(rows),"rows")
out=open("repos.tsv","w"); n=0
for r in rows:
    repo,odk=r[0].strip(),r[1].strip()
    if repo in done: continue
    ids=byrepo.get(repo.lower(),[]); n+=1
    out.write(f"{repo}\t{odk}\t{','.join(ids)}\n")
print(n,"left")
