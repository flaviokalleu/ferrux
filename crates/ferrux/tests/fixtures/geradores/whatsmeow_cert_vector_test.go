package whatsmeow

// Gera uma cadeia de certificados Noise sintética e a confere com o
// verifyServerCert do whatsmeow, trocando a raiz do WhatsApp por uma sintética.

import (
	"encoding/hex"
	"fmt"
	"testing"

	"go.mau.fi/libsignal/ecc"
	"google.golang.org/protobuf/proto"

	"go.mau.fi/whatsmeow/proto/waCert"
)

func ferruxKey(seed byte) *ecc.ECKeyPair {
	priv := make([]byte, 32)
	for i := range priv {
		priv[i] = seed + byte(i)
	}
	return ecc.CreateKeyPair(priv)
}

func TestFerruxCertVector(t *testing.T) {
	root := ferruxKey(0x90)
	inter := ferruxKey(0xA0)
	leafStatic := ferruxKey(0x50) // mesmo segredo do servidor no vetor Noise
	pub := func(k *ecc.ECKeyPair) []byte { b := k.PublicKey().PublicKey(); return b[:] }
	const notBefore, notAfter = 1_700_000_000, 2_000_000_000

	interDetails, _ := proto.Marshal(&waCert.CertChain_NoiseCertificate_Details{
		Serial: proto.Uint32(7), IssuerSerial: proto.Uint32(0), Key: pub(inter),
		NotBefore: proto.Uint64(notBefore), NotAfter: proto.Uint64(notAfter),
	})
	leafDetails, _ := proto.Marshal(&waCert.CertChain_NoiseCertificate_Details{
		Serial: proto.Uint32(9), IssuerSerial: proto.Uint32(7), Key: pub(leafStatic),
		NotBefore: proto.Uint64(notBefore), NotAfter: proto.Uint64(notAfter),
	})
	interSig := ecc.CalculateSignature(root.PrivateKey(), interDetails)
	leafSig := ecc.CalculateSignature(inter.PrivateKey(), leafDetails)
	chain, _ := proto.Marshal(&waCert.CertChain{
		Intermediate: &waCert.CertChain_NoiseCertificate{Details: interDetails, Signature: interSig[:]},
		Leaf:         &waCert.CertChain_NoiseCertificate{Details: leafDetails, Signature: leafSig[:]},
	})

	WACertPubKey = [32]byte(pub(root))
	if err := verifyServerCert(chain, pub(leafStatic)); err != nil {
		t.Fatal(err)
	}
	bad := append([]byte{}, chain...)
	bad[len(bad)-1] ^= 1
	if verifyServerCert(bad, pub(leafStatic)) == nil {
		t.Fatal("assinatura adulterada aceita")
	}
	out := func(k string, v []byte) { fmt.Printf("%s\t%s\n", k, hex.EncodeToString(v)) }
	out("root_public", pub(root))
	out("leaf_static_public", pub(leafStatic))
	out("cert_chain", chain)
	out("intermediate_details", interDetails)
	out("intermediate_signature", interSig[:])
	fmt.Printf("not_before\t%d\nnot_after\t%d\n", notBefore, notAfter)
}
