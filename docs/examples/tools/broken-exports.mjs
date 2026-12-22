/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Faults put into the exports of catalog-products.ifcx, to show that check-ifc.mjs and the IDS find them. Each is
// {name, ids, from, to, of}: the first match of `from` in the text of the export becomes `to`; `ids` says that the IDS
// has to find it too and not the script alone; `of` names a case of export-cases.mjs to break in place of the example.
// `{IFCLOCALPLACEMENT 2}` in `from` or `to` stands for the reference of the second such instance.
const fault = (name, from, to, { of, ids = true } = {}) => ({ name, from, to, of, ids });
const scriptOnly = (name, from, to, of) => fault(name, from, to, { of, ids: false });
const BOUNDED = 'bounded standard properties and a user-defined type';

export const FAULTS = [
  // What the IDS states.
  fault('an occurrence of another class', "=IFCPIPEFITTING('", "=IFCDUCTFITTING('"),
  fault('a type of another class', "=IFCPIPEFITTINGTYPE('", "=IFCDUCTFITTINGTYPE('"),
  fault('another PredefinedType', '.BEND.', '.CONNECTOR.'),
  fault('another GlobalId of an occurrence', "=IFCSANITARYTERMINAL('0", "=IFCSANITARYTERMINAL('1"),
  fault('an occurrence of another type', /(=IFCRELDEFINESBYTYPE\([^(]*\([^)]*\),){IFCSANITARYTERMINALTYPE 1}/, '$1{IFCSANITARYTERMINALTYPE 2}'),
  fault('an occurrence of no type', /(=IFCRELDEFINESBYTYPE\([^(]*\([^)]*\),){IFCPIPEFITTINGTYPE 1}/, '$1{IFCSANITARYTERMINALTYPE 2}'),
  fault('another name', "$,'Basin_2',", "$,'Basin_3',"),
  fault('another tag of a type', "'WB-600-450',$,.WASHHANDBASIN.", "'WB-600-451',$,.WASHHANDBASIN."),
  fault('a storey in no building', /(=IFCRELAGGREGATES\([^(]*){IFCBUILDING 1},\(#\d+\)/, '$1{IFCBUILDING 1},()'),
  fault('an occurrence in no storey', /(=IFCRELCONTAINEDINSPATIALSTRUCTURE\([^(]*\()#\d+,/, '$1'),
  fault('another value', "'Width',$,IFCLENGTHMEASURE(0.6)", "'Width',$,IFCLENGTHMEASURE(0.61)"),
  fault('another data type', "'Width',$,IFCLENGTHMEASURE(0.6)", "'Width',$,IFCREAL(0.6)"),
  fault('another property name', "'Width',$,IFCLENGTHMEASURE(0.6)", "'Breadth',$,IFCLENGTHMEASURE(0.6)"),
  fault('another value in a standard set', "'ModelLabel',$,IFCLABEL('B600')", "'ModelLabel',$,IFCLABEL('B601')"),
  fault('a property that the type must not have', /(=IFCPROPERTYSET\([^(]*'IfcxParam_Catalog',\$,\()([\s\S]*?)\nENDSEC;\nEND-/, "$1#999999,$2\n#999999=IFCPROPERTYSINGLEVALUE('ValidTo',$,IFCDATE('2027-01-01'),$);\nENDSEC;\nEND-"),
  fault('a GTIN with a letter', "'GTIN',$,IFCIDENTIFIER('9520000006006')", "'GTIN',$,IFCIDENTIFIER('952000000600X')"),
  fault('another status', "IFCLABEL('active')", "IFCLABEL('on sale')"),
  fault('another text in one language', "IFCTEXT('Wall basin 600')", "IFCTEXT('Wall basin')"),
  fault('another classification code', "/MC000287','MC000287'", "/MC000287','MC000288'"),
  fault('another classification system', "'ETIM MC'", "'ETIM'"),
  fault('another classification URI', "/MC000287','MC000287'", "/MC000288','MC000287'"),
  fault('another material', "=IFCMATERIAL('CERAMIC'", "=IFCMATERIAL('STEEL'"),
  fault('another flow direction', '.SINK.,.PIPE.', '.SOURCE.,.PIPE.'),
  fault('another PredefinedType of a port', '.SINK.,.PIPE.', '.SINK.,.DUCT.'),
  fault('a port that is not nested', /(=IFCRELNESTS\([^(]*\()#\d+,/, '$1'),
  // What it cannot state.
  scriptOnly('a set point written as an upper bound', /('RatedCurrent',\$),\$,\$,\$,(IFC\w+\([\d.]+\))/, '$1,$2,$$,$$,$$', BOUNDED),
  scriptOnly('the library reference of another type', /(=IFCLIBRARYREFERENCE\('[^']*copper-elbow[\s\S]*?=IFCRELASSOCIATESLIBRARY\([^(]*\(#\d+\)),#\d+/, '$1,{IFCLIBRARYREFERENCE 2}'),
  scriptOnly('a relationship with another GlobalId', "=IFCRELDEFINESBYTYPE('1", "=IFCRELDEFINESBYTYPE('2"),
  scriptOnly('a map of another type', /=IFCMAPPEDITEM\({IFCREPRESENTATIONMAP 1},/, '=IFCMAPPEDITEM({IFCREPRESENTATIONMAP 3},'),
  scriptOnly('a map with another origin', /(=IFCREPRESENTATIONMAP\(){IFCAXIS2PLACEMENT3D 1},/, '$1{IFCAXIS2PLACEMENT3D 2},'),
  scriptOnly('a mapped item that is scaled', /(=IFCCARTESIANTRANSFORMATIONOPERATOR3D\(\$,\$,#\d+),\$/, '$1,2.'),
  scriptOnly('a clearance that is not closed', ',$,.T.,((', ',$,.F.,(('),
  scriptOnly('a clearance with another kind', "'functional','functional',.F.", "'functional','installation',.F."),
  scriptOnly('a clearance that belongs to the product', "'functional','functional',.F.", "'functional','functional',.T."),
  scriptOnly('a clearance aspect with the shape of another', /('Clearance','Tessellation',)\({IFCTRIANGULATEDFACESET 2}\)/, '$1({IFCTRIANGULATEDFACESET 3})'),
  scriptOnly('a triangle turned round', '((1,3,2),', '((1,2,3),'),
  scriptOnly('a point 1 mm away', '((-0.3,-0.45,-0.16),', '((-0.301,-0.45,-0.16),'),
  scriptOnly('an occurrence placed relative to the building', /(=IFCLOCALPLACEMENT\(){IFCLOCALPLACEMENT 3},/, '$1{IFCLOCALPLACEMENT 2},'),
  scriptOnly('a port placed relative to the storey', /(=IFCLOCALPLACEMENT\(){IFCLOCALPLACEMENT 10},/, '$1{IFCLOCALPLACEMENT 3},'),
  scriptOnly('a direction the other way round', /(=IFCDIRECTION\(\()1\.,/, '$1-1.,'),
  scriptOnly('ports in another order', /(=IFCRELNESTS\([^(]*\()(#\d+),(#\d+)/, '$1$3,$2'),
  scriptOnly('a type that is not declared', /(=IFCRELDECLARES\([^(]*\()#\d+,/, '$1'),
  scriptOnly('a unit that is given twice', /(=IFCUNITASSIGNMENT\(\((#\d+))/, '$1,$2'),
  scriptOnly('a unit that nothing needs', /=IFCUNITASSIGNMENT\(\((.*)\nENDSEC;\nEND-/s, "=IFCUNITASSIGNMENT((#999999,$1\n#999999=IFCSIUNIT(*,.POWERUNIT.,$,.WATT.);\nENDSEC;\nEND-"),
  scriptOnly('no unit for areas', /(=IFCUNITASSIGNMENT\(\(#\d+,#\d+),#\d+/, '$1'),
  scriptOnly('a material with a second reference', /\n(#\d+=IFCEXTERNALREFERENCERELATIONSHIP\([^#]*)#\d+,(.*)/, "\n#999998=IFCLIBRARYREFERENCE('https://wrong.example','CERAMIC',$,$,$,$);\n#999999=IFCEXTERNALREFERENCERELATIONSHIP($,$,#999998,$2\n$1{IFCLIBRARYREFERENCE 1},$2"),
  scriptOnly('integers in a point', '=IFCCARTESIANPOINT((0.,0.,0.))', '=IFCCARTESIANPOINT((0,0,0))'),
  scriptOnly('another time stamp', "'2026-12-04T00:00:00Z'", "'2026-12-05T00:00:00Z'"),
  scriptOnly('a time stamp that no clock shows', "'2026-12-04T00:00:00Z'", "'2026-99-99T99:99:99Z'"),
  scriptOnly('another author', "('ifcx-param example')", "('')"),
  scriptOnly('another view in the header', /\[ReferenceView[^\]]*\]/, '[DesignTransferView_V1.0]'),
];

/** The text of an export with one fault in it. */
export function broken(text, { name, from, to }) {
  const refer = (pattern) => pattern.replace(/\{(IFC\w+) (\d+)\}/g, (_, entity, n) => [...text.matchAll(new RegExp(`^(#\\d+)=${entity}\\(`, 'gm'))][n - 1][1]);
  const out = text.replace(from instanceof RegExp ? new RegExp(refer(from.source), from.flags) : from, refer(to));
  if (out === text) throw new Error(`the export has nothing to break for: ${name}`);
  return out;
}
