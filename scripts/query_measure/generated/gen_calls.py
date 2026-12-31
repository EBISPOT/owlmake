D=['string','token','normalizedString','language','Name','NCName','NMTOKEN','ID','anyURI']
out=[]
T=['"%s"^^xsd:%s'%(v,d) for d in D for v in ('x','X y')]+['"x"^^<http://ex/t>','"x"@en','"x"']
for t in T:
    for f in ['STRLEN(%s)','UCASE(%s)','LCASE(%s)','SUBSTR(%s,1,1)','SUBSTR(%s,1)','STRSTARTS(%s,"x")','STRSTARTS("xy",%s)','STRENDS(%s,"x")','STRENDS("yx",%s)','CONTAINS(%s,"x")','CONTAINS("yxy",%s)','STRBEFORE(%s,"x")','STRBEFORE("axb",%s)','STRAFTER(%s,"x")','STRAFTER("axb",%s)','CONCAT(%s,"a")','CONCAT("a",%s)','CONCAT(%s,%s)','REPLACE(%s,"x","y")','REGEX(%s,"x")','ENCODE_FOR_URI(%s)','MD5(%s)','STR(%s)','LANG(%s)','DATATYPE(%s)','(%s = "x")','(%s < "y")','("x" = %s)','STRLANG(%s,"en")','STRDT(%s,xsd:string)','IRI(%s)','xsd:string(%s)','isLiteral(%s)','STRLANG("x",%s)','(!%s)','IF(%s,1,2)','COALESCE(%s,1)']:
        out.append(f.replace('%s',t))
V={'integer':'5','decimal':'5.0','double':'5E0','float':'5E0','boolean':'true','dateTime':'2020-01-01T00:00:00Z','date':'2020-01-01','string':'5','int':'5','nonNegativeInteger':'5','duration':'P1D','time':'10:00:00'}
for u,v in V.items():
    for w in (' %s ','%s ',' %s','\\t%s','%s\\n','%s','a%s'):
        x='"%s"^^xsd:%s'%(w%v,u)
        for t in ['integer','decimal','double','float','boolean','dateTime','date','string','int','duration']: out.append('xsd:%s(%s)'%(t,x))
        for f in ['(%s + 1)','(%s = %s)','(%s = '+'"%s"^^xsd:%s'%(v,u)+')','ABS(%s)','isNumeric(%s)','STR(%s)','DATATYPE(%s)','YEAR(%s)','(!%s)','(-%s)','(%s < 7)']: out.append(f.replace('%s',x))
open('calls.txt','w').write('\n'.join(dict.fromkeys(out))+'\n'); print(len(dict.fromkeys(out)))
