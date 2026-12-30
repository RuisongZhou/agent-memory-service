"""Instrument an external snapshot, never the application workspace."""
import sys,tarfile,os
from pathlib import Path
from xml.etree import ElementTree
here=Path(__file__).resolve().parent
out=Path(sys.argv[1])
version,package=sys.argv[2:]
src=out/"src"
src.mkdir(parents=True,exist_ok=False)
with tarfile.open(out.parent/version/'source.tgz') as t:
    t.extractall(src,filter="data")
os.chdir(src/'android')
def change(path,a,b):
    p=Path(path)
    s=p.read_text()
    assert a in s,a
    p.write_text(s.replace(a,b))
namespace=ElementTree.parse('AndroidManifest.xml').getroot().attrib['package']
for f in ['AndroidManifest.xml','test/AndroidManifest.xml']:
    change(f,namespace,package)
change('AndroidManifest.xml','android:name=".AgentMemoryService"',f'android:name="{namespace}.AgentMemoryService"')
change('AndroidManifest.xml','<application ','<application android:debuggable="true" ')
change('test/AndroidManifest.xml',package+'.BinderTest',namespace+'.BinderTest')
change('test/AndroidManifest.xml','<application/>','<application android:debuggable="true"/>')
change(Path('java',*namespace.split('.'),'AgentMemoryService.java'),namespace+'.BIND',package+'.BIND')
change('test/BinderTest.java',f'setClassName("{namespace}",',f'setClassName("{package}",')
change('test/BinderTest.java','    private void verify() throws Exception {',(here/'workload.java.inc').read_text()+'\n    private void verify() throws Exception {')
change('test/BinderTest.java','check(serviceTest ||','check(phase.startsWith("perf") || serviceTest ||')
change('test/BinderTest.java','if (serviceTest) serviceVectors();','if(phase.startsWith("perf")) measure(); else if (serviceTest) serviceVectors();')
change('build.sh','out="$V/cache/ams"','out="$PWD/../../apk"')
change('build.sh','key="$out/debug.jks"','key="$V/cache/ams/debug.jks"')
change('Cargo.toml','["bundled"]','["bundled","trace"]')
change('src/runtime.rs','use super::*;', 'use super::*;\n'+(here/'metrics.rs.inc').read_text())
change('src/runtime.rs','db.as_mut().unwrap().handle(&raw)','measure(db.as_mut().unwrap(),&raw)')
change('src/runtime.rs','*db = Some(Store::open(&path)?);','*db = Some(Store::open(&path)?); db.as_mut().unwrap().db.trace(Some(trace_sql));')
change('src/native.rs','unsafe { zvec_collection_flush(', 'unsafe { crate::runtime::flush(); zvec_collection_flush(')
change('src/native.rs','                    ams_write(', '                    crate::runtime::write(); ams_write(')
