// Gera vetores da fase 3 com o código do whatsmeow: ClientPayload de registro
// e de login, QR e pair-success (HMAC, assinatura da conta e do dispositivo).
// A aleatoriedade das assinaturas vem de um fluxo determinístico registrado.
// Copiar para a raiz do whatsmeow e rodar: go test -run TestFerruxPair -v .
package whatsmeow

import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"testing"

	"go.mau.fi/libsignal/ecc"
	"google.golang.org/protobuf/proto"

	"go.mau.fi/whatsmeow/proto/waAdv"
	"go.mau.fi/whatsmeow/store"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/util/keys"
)

type ferruxRand struct {
	counter uint64
	log     []byte
}

func (r *ferruxRand) Read(p []byte) (int, error) {
	for i := range p {
		var c [8]byte
		binary.BigEndian.PutUint64(c[:], r.counter/32)
		h := sha256.Sum256(append([]byte("ferrux-pair-rng"), c[:]...))
		p[i] = h[r.counter%32]
		r.counter++
	}
	r.log = append(r.log, p...)
	return len(p), nil
}

func (r *ferruxRand) take() []byte { out := r.log; r.log = nil; return out }

func ferruxPairKey(name string) *keys.KeyPair {
	h := sha256.Sum256([]byte("ferrux-pair-" + name))
	return keys.NewKeyPairFromPrivateKey(h)
}

func ferruxPairOut(name string, b []byte) { fmt.Printf("%s\t%s\n", name, hex.EncodeToString(b)) }

func TestFerruxPair(t *testing.T) {
	rng := &ferruxRand{}
	rand.Reader = rng
	store.DeviceProps.Os = proto.String("Ferrux")

	noise := ferruxPairKey("noise")
	identity := ferruxPairKey("identity")
	spkPair := ferruxPairKey("signed-prekey")
	rng.take()
	spk := &keys.PreKey{KeyPair: *spkPair, KeyID: 1, Signature: identity.Sign(spkPair)}
	ferruxPairOut("noise_private", noise.Priv[:])
	ferruxPairOut("identity_private", identity.Priv[:])
	ferruxPairOut("spk_private", spkPair.Priv[:])
	ferruxPairOut("spk_sig_random", rng.take())
	ferruxPairOut("spk_signature", spk.Signature[:])
	adv := sha256.Sum256([]byte("ferrux-pair-adv-secret"))
	ferruxPairOut("adv_secret", adv[:])

	dev := &store.Device{NoiseKey: noise, IdentityKey: identity, SignedPreKey: spk, RegistrationID: 0x01020304, AdvSecretKey: adv[:]}
	reg, err := proto.Marshal(dev.GetClientPayload())
	if err != nil {
		t.Fatal(err)
	}
	ferruxPairOut("wa_version", []byte(store.GetWAVersion().String()))
	ferruxPairOut("registration_payload", reg)
	jid := types.NewADJID("5511999990000", 0, 7)
	dev.ID = &jid
	login, err := proto.Marshal(dev.GetClientPayload())
	if err != nil {
		t.Fatal(err)
	}
	ferruxPairOut("login_payload", login)

	cli := &Client{Store: dev}
	ferruxPairOut("qr_ref", []byte("2@ferrux-ref-sintetica"))
	ferruxPairOut("qr", []byte(cli.makeQRData([]byte("2@ferrux-ref-sintetica"), cli.getQRClientType())))

	// pair-success: o celular (chave da conta) assina os detalhes e a chave de identidade do companheiro.
	account := ferruxPairKey("account")
	ferruxPairOut("account_private", account.Priv[:])
	details, _ := proto.Marshal(&waAdv.ADVDeviceIdentity{RawID: proto.Uint32(123456), Timestamp: proto.Uint64(1800000000), KeyIndex: proto.Uint32(3)})
	msg := concatBytes(AdvAccountSignaturePrefix, details, identity.Pub[:])
	rng.take()
	accSig := ecc.CalculateSignature(ecc.NewDjbECPrivateKey(*account.Priv), msg)
	ferruxPairOut("account_sig_random", rng.take())
	signed := &waAdv.ADVSignedDeviceIdentity{Details: details, AccountSignatureKey: account.Pub[:], AccountSignature: accSig[:]}
	signedBytes, _ := proto.Marshal(signed)
	mac := hmac.New(sha256.New, adv[:])
	mac.Write(signedBytes)
	container, _ := proto.Marshal(&waAdv.ADVSignedDeviceIdentityHMAC{Details: signedBytes, HMAC: mac.Sum(nil)})
	ferruxPairOut("device_identity_container", container)

	if !verifyAccountSignature(signed, identity, false) {
		t.Fatal("assinatura da conta recusada")
	}
	rng.take()
	signed.DeviceSignature = generateDeviceSignature(signed, identity)[:]
	ferruxPairOut("device_sig_random", rng.take())
	account2, _ := proto.Marshal(signed)
	ferruxPairOut("account_with_device_signature", account2)
	signed.AccountSignatureKey = nil
	selfSigned, _ := proto.Marshal(signed)
	ferruxPairOut("self_signed_device_identity", selfSigned)
}
