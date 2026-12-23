terraform {
  required_version = ">= 1.5"
}

module "network" {
  source      = "../../modules/network"
  environment = "production"
}

module "ingest" {
  source      = "../../modules/ingest"
  environment = "production"
}

module "metadata" {
  source      = "../../modules/metadata"
  environment = "production"
}

module "dashboard" {
  source      = "../../modules/dashboard"
  environment = "production"
}

module "registry" {
  source      = "../../modules/registry"
  environment = "production"
}

module "identity" {
  source      = "../../modules/identity"
  environment = "production"
}

module "kms" {
  source      = "../../modules/kms"
  environment = "production"
}
