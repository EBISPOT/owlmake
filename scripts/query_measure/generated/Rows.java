import org.obolibrary.robot.*; import org.semanticweb.owlapi.model.*; import org.apache.jena.query.*; import java.io.*; import java.nio.file.*;
public class Rows { public static void main(String[] a) throws Exception { OWLOntology o=new IOHelper().loadOntology(new File("d.ttl"),false); Dataset d=QueryOperation.loadOntologyAsDataset(o,false);
 for(String f:a) for(int r=1;r<=2;r++) try { QueryOperation.runQuery(d,Files.readString(Paths.get(f)),new File(f+".r"+r),org.apache.jena.riot.Lang.TSV);} catch(Throwable t){ System.err.println(f+" "+t);} } }
