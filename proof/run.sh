#!/bin/bash
# どこまで破られても守られるかを、世界ごとに確かめる。
#   old＝X25519 と Ed25519 が完全に破れた　new＝ML-KEM と ML-DSA が完全に破れた　psk＝合言葉が盗まれた　3 つとも（all）なら破れるはず＝検査が働いている証拠
cd "$(dirname "$0")"; T=$(mktemp -d); trap 'rm -rf $T' EXIT; PV=${PV:-proverif}
O='reduc forall x: exp_; dlog(ex(g, x)) = x. reduc forall s: edsk; ebreak(epk(s)) = s.'; N='reduc forall s: kemsk; kbreak(kpk(s)) = s. reduc forall p: kempk, r: bitstring; cbreak(kct(p, r)) = r. reduc forall s: dsask; dbreak(dpk(s)) = s.'; L='out(net, pskC);'
one(){ python3 -c "import sys;print(open('handshake.pv.in').read().replace('@BREAK@',sys.argv[1]).replace('@LEAK@',sys.argv[2]))" "$2" "$3" > $T/$1.pv; timeout ${LIMIT:-3300} $PV $T/$1.pv > $T/$1.out 2>&1; echo $? > $T/$1.rc; }
one none "" "" & one old+new "$O $N" "" & one psk "" "$L" & one old+psk "$O" "$L" & one new+psk "$N" "$L" & one all "$O $N" "$L" & wait
bad=0; for w in none old+new psk old+psk new+psk all; do echo "== $w（終了 $(cat $T/$w.rc)）"; grep '^RESULT\|rror' $T/$w.out | cut -c1-170
 t(){ grep -c "^RESULT $1.* is true" $T/$w.out; }; sec=$(t 'not attacker'); inj=$(t 'inj-event'); kn=$(t 'event(answer'); go=$(grep -c '^RESULT not event(cDone.*is false' $T/$w.out)
 case $w in all) [ "$sec$inj$kn" = 000 ];; none) [ "$sec$inj$kn$go" = 3211 ];; old+new) [ "$sec" = 3 ] && [ "$kn$go" = 11 ];; *) [ "$sec$inj$kn$go" = 3201 ];; esac || { bad=1; echo "   ★期待と違う"; }; done
[ $bad = 0 ] && echo "手順の検証: 全部合格" || echo "手順の検証: ★不合格"; exit $bad
