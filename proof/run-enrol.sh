#!/bin/bash
# 登録の道の証明。code＝QR の合言葉が最初から攻撃者に知られている　noeyes＝番号を見ずに「はい」を押す（登録の決まりが破れるはず）　all＝全部破れた（検査が働いている証拠）
cd "$(dirname "$0")"; T=$(mktemp -d); trap 'rm -rf $T' EXIT; PV=${PV:-proverif}; eval "$(grep -E "^O='" run.sh)"; C='out(net, CODE);'; P='[private]'
one(){ python3 -c "import sys;h=open('handshake.pv.in').read();print((h[:h.rindex('@BREAK@')]+sys.argv[1]+open('enrol.pv.in').read()).replace('@EYES@',sys.argv[2]).replace('@LEAK@',sys.argv[3]))" "$2" "$3" "$4" > $T/$1.pv; timeout ${LIMIT:-1500} $PV $T/$1.pv > $T/$1.out 2>&1; echo $? > $T/$1.rc; }
one none "" "$P" "" & one code "" "$P" "$C" & one code+old "$O" "$P" "$C" & one code+new "$N" "$P" "$C" & one noeyes "" "" "$C" & one all "$O $N" "$P" "$C" & wait; bad=0
for w in none code code+old code+new noeyes all; do echo "== $w（終了 $(cat $T/$w.rc)）"; grep '^RESULT\|rror' $T/$w.out | cut -c1-170; s=$(grep -c '^RESULT not attacker.*is true' $T/$w.out)$(grep -c '^RESULT event(enrolled.*is true' $T/$w.out)$(grep -c '^RESULT not event(kept.*is false' $T/$w.out)
 case $w in all) [ "${s:0:1}" = 0 ] && [ "$(cat $T/all.rc)" = 0 ];; noeyes) grep -q "^RESULT event(enrolled.*is false" $T/noeyes.out;; *) [ "$s" = 111 ];; esac || { bad=1; echo "   ★期待と違う ($s)"; }; done; [ $bad = 0 ] && echo "登録の検証: 全部合格" || echo "登録の検証: ★不合格"; exit $bad
