'use strict';
// contracts/가 쓰는 만큼만 구현한 JSON Schema 검사기.
// 모르는 키워드를 만나면 조용히 통과시키지 않고 오류를 낸다. 그때는 여기에 구현을 추가한다.
const ANNOTATIONS = ['$schema', 'title', 'description'];

const typeOf = function (v) { return v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v; };
const isType = function (t, v) { return t === 'integer' ? Number.isInteger(v) : typeOf(v) === t; };
const has = function (o, k) { return Object.prototype.hasOwnProperty.call(o, k); };

const RULES = {
  type: function (t, v, at, out) { if (![].concat(t).some(function (x) { return isType(x, v); })) out.push(at + ': 타입이 ' + [].concat(t).join('|') + '이어야 하는데 ' + typeOf(v)); },
  const: function (c, v, at, out) { if (v !== c) out.push(at + ': ' + JSON.stringify(c) + '이어야 함'); },
  enum: function (e, v, at, out) { if (e.indexOf(v) === -1) out.push(at + ': 허용되지 않은 값 ' + JSON.stringify(v)); },
  minimum: function (m, v, at, out) { if (typeof v === 'number' && v < m) out.push(at + ': ' + m + ' 이상이어야 함'); },
  minLength: function (m, v, at, out) { if (typeof v === 'string' && v.length < m) out.push(at + ': 길이가 ' + m + ' 이상이어야 함'); },
  maxItems: function (m, v, at, out) { if (Array.isArray(v) && v.length > m) out.push(at + ': 항목이 ' + m + '개 이하여야 함'); },
  pattern: function (p, v, at, out) { if (typeof v === 'string' && !new RegExp(p).test(v)) out.push(at + ': 형식이 맞지 않음 ' + JSON.stringify(v)); },
  required: function (keys, v, at, out) { if (typeOf(v) === 'object') keys.forEach(function (k) { if (!has(v, k)) out.push(at + '.' + k + ': 필수 항목이 없음'); }); },
  properties: function (props, v, at, out) { if (typeOf(v) === 'object') Object.keys(props).forEach(function (k) { if (has(v, k)) check(props[k], v[k], at + '.' + k, out); }); },
  additionalProperties: function (allowed, v, at, out, schema) {
    if (allowed !== false) throw new Error('additionalProperties는 false만 지원함');
    if (typeOf(v) === 'object') Object.keys(v).forEach(function (k) { if (!has(schema.properties || {}, k)) out.push(at + '.' + k + ': 정의되지 않은 항목'); });
  },
  items: function (s, v, at, out) { if (Array.isArray(v)) v.forEach(function (x, i) { check(s, x, at + '[' + i + ']', out); }); },
  allOf: function (list, v, at, out) { list.forEach(function (s) { check(s, v, at, out); }); },
  if: function (cond, v, at, out, schema) {
    const branch = check(cond, v, at, []).length ? schema.else : schema.then;
    if (branch) check(branch, v, at, out);
  },
  then: function () {},
  else: function () {},
};

function check(schema, value, at, out) {
  Object.keys(schema).forEach(function (k) {
    if (ANNOTATIONS.indexOf(k) !== -1) return;
    if (!RULES[k]) throw new Error('json-schema.cjs가 지원하지 않는 키워드: ' + k);
    RULES[k](schema[k], value, at, out, schema);
  });
  return out;
}

module.exports = function (schema, value) { return check(schema, value, '', []); };
