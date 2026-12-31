PREFIX : <http://example.org/>
INSERT { ?wide :asLongAs ?long }
WHERE { { ?wide :width ?number } UNION { ?wide :depth ?number } ?long :length ?number }
